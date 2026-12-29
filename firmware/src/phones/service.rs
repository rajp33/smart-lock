//! The Bluetooth service: advertising, connections and message pieces.

use alloc::vec::Vec;

use defmt::{info, warn};
use embassy_futures::join::join3;
use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::mutex::Mutex;
use embassy_time::{Duration, Instant, Timer};
use smart_lock_core::access::log::describe;
use smart_lock_core::access::message::{Assembler, Kind, pieces};
use smart_lock_core::access::request::Reply;
use smart_lock_core::access::session::{Action, Session};
use smart_lock_core::ble::{
    FLAG_PAIRING, FLAGS_COMPANY, FROM_LOCK_UUID, SERVICE_UUID, TO_LOCK_UUID, device_name,
};
use trouble_host::att::{AttClient, AttCmd, AttReq};
use trouble_host::prelude::*;

use super::{AIR_SLICE, Air, MAX_CONNECTIONS, Phones, calculate, now_ms};
use crate::components::lock;
use crate::random::ChipRng;

/// How often limits, removed phones and the lock's status are checked.
const TICK: Duration = Duration::from_millis(100);
/// How often an advertiser checks whether it must change or stop.
const ADVERTISING_TICK: Duration = Duration::from_millis(250);
/// A short rest between two advertisements, so that others get a turn.
const REST: Duration = Duration::from_millis(20);
/// Wait before trying again after the radio refused something.
const RETRY: Duration = Duration::from_secs(1);
/// ATT header of a notification.
const NOTIFY_OVERHEAD: usize = 3;

type Pool = DefaultPacketPool;
type Link<'a, 'b> = GattConnection<'a, 'b, Pool>;

#[gatt_server(connections_max = MAX_CONNECTIONS)]
struct Server {
    lock: LockService,
}

#[gatt_service(uuid = SERVICE_UUID.to_le_bytes())]
struct LockService {
    #[characteristic(uuid = TO_LOCK_UUID.to_le_bytes(), write, write_without_response)]
    to_lock: [u8; 0],
    #[characteristic(uuid = FROM_LOCK_UUID.to_le_bytes(), notify)]
    from_lock: [u8; 0],
}

/// Why a connection ended. Only for the lock's own log.
type Reason = &'static str;

impl Phones {
    /// Serve up to three phones at once. Never returns.
    pub async fn serve<C: Controller>(&self, peripheral: Peripheral<'_, C, Pool>, air: &Air) {
        let mac = esp_hal::efuse::base_mac_address();
        let name = device_name(mac.as_bytes().try_into().expect("6-byte address"));
        let server = Server::new_with_config(GapConfig::Peripheral(PeripheralConfig {
            name: core::str::from_utf8(&name).expect("the name is ASCII"),
            appearance: &appearance::access_control::DOOR_LOCK,
        }))
        .expect("the service fits its table");
        let peripheral = Mutex::<NoopRawMutex, _>::new(peripheral);
        let slot = |number| self.slot(number, &peripheral, &server, &name, air);
        select(join3(slot(1), slot(2), slot(3)), self.watch_button()).await;
    }

    /// Serve one phone after another.
    async fn slot<C: Controller>(
        &self,
        number: u8,
        peripheral: &Mutex<NoopRawMutex, Peripheral<'_, C, Pool>>,
        server: &Server<'_>,
        name: &[u8],
        air: &Air,
    ) {
        loop {
            let connection = {
                let _turn = air.turn.lock().await;
                let mut peripheral = peripheral.lock().await;
                let pairing = self.access.borrow().pairing_open(now_ms());
                match select(
                    advertise(&mut peripheral, name, pairing),
                    self.advertised_enough(pairing, air),
                )
                .await
                {
                    Either::First(result) => result,
                    Either::Second(()) => Ok(None),
                }
            };
            let connection = match connection {
                Ok(Some(connection)) => connection,
                Ok(None) => {
                    Timer::after(REST).await;
                    continue;
                }
                Err(reason) => {
                    warn!("PHONE {}: {}, trying again", number, reason);
                    Timer::after(RETRY).await;
                    continue;
                }
            };
            self.connected.set(self.connected.get() + 1);
            info!("PHONE {}: connected", number);
            match connection.with_attribute_server(server) {
                Ok(link) => {
                    let reason = self.talk(number, server, &link).await;
                    info!("PHONE {}: {}", number, reason);
                    hang_up(&link).await;
                }
                Err(_) => warn!("PHONE {}: the service did not start", number),
            }
            self.connected.set(self.connected.get() - 1);
        }
    }

    /// Wait until the advertisement is out of date, or Matter needs a turn.
    async fn advertised_enough(&self, pairing: bool, air: &Air) {
        let start = Instant::now();
        loop {
            Timer::after(ADVERTISING_TICK).await;
            if self.access.borrow().pairing_open(now_ms()) != pairing
                || (air.matter_waits.get() && start.elapsed() >= AIR_SLICE)
            {
                return;
            }
        }
    }

    /// Talk to one phone until it leaves or breaks a rule.
    async fn talk(&self, number: u8, server: &Server<'_>, link: &Link<'_, '_>) -> Reason {
        let mut session = Session::new(now_ms());
        let mut assembler = Assembler::new();
        let hang_ups = self.hang_ups.get();
        let mut shown = lock::status_and_jam();
        loop {
            let event = select(link.next(), Timer::after(TICK)).await;
            if self.hang_ups.get() != hang_ups {
                return "disconnected by the button";
            }
            if session.must_close(&self.access.borrow(), now_ms()) {
                return "too slow, idle or removed";
            }
            let event = match event {
                Either::First(GattConnectionEvent::Disconnected { .. }) => return "left",
                Either::First(GattConnectionEvent::Gatt { event }) => event,
                Either::First(_) => continue,
                Either::Second(()) => {
                    let current = lock::status_and_jam();
                    if current != shown && session.phone().is_some() {
                        shown = current;
                        if let Err(reason) = self.send_status(&mut session, server, link).await {
                            return reason;
                        }
                    }
                    continue;
                }
            };

            let (message, reply) = match event {
                GattEvent::Write(event) if event.handle() == server.lock.to_lock.handle => {
                    let piece = match event.payload().incoming() {
                        AttClient::Request(AttReq::Write { data, .. })
                        | AttClient::Command(AttCmd::Write { data, .. }) => {
                            assembler.push(data, |kind| session.limit(kind))
                        }
                        _ => Ok(None),
                    };
                    match piece {
                        // The piece is not kept in the service's own table.
                        Ok(message) => (message, event.accept_unprocessed()),
                        Err(_) => return "sent something that isn't allowed",
                    }
                }
                event => (None, event.accept()),
            };
            if let Ok(reply) = reply {
                reply.send().await;
            }
            if let Some((kind, message)) = message {
                let was_accepted = session.phone().is_some();
                if let Err(reason) = self.handle(&mut session, kind, message, server, link).await {
                    return reason;
                }
                if !was_accepted && session.phone().is_some() {
                    info!("PHONE {}: accepted", number);
                }
            }
        }
    }

    /// Carry out what a complete message leads to.
    async fn handle(
        &self,
        session: &mut Session,
        kind: Kind,
        message: Vec<u8>,
        server: &Server<'_>,
        link: &Link<'_, '_>,
    ) -> Result<(), Reason> {
        let mut action = session.message(
            kind,
            message,
            &mut self.access.borrow_mut(),
            now_ms(),
            &mut ChipRng,
        );
        loop {
            let reply = match action {
                Action::Calculate(job) => {
                    let done = calculate::run(job).await;
                    action =
                        session.finish(done, &mut self.access.borrow_mut(), now_ms(), &mut ChipRng);
                    continue;
                }
                Action::Send(kind, message) => {
                    return send(server, link, kind, &message).await;
                }
                Action::SendStatus => return self.send_status(session, server, link).await,
                Action::Move(request) => {
                    let result = lock::submit(self.registry, request, &*self.access.borrow());
                    session.moved(result)
                }
                Action::SendLogs => {
                    let lines = {
                        let access = self.access.borrow();
                        lock::history()
                            .iter()
                            .flatten()
                            .map(|record| describe(record, &access, now_ms()))
                            .collect()
                    };
                    session.seal(&Reply::Logs { lines })
                }
                Action::Close => return Err("refused"),
            };
            let reply = reply.ok_or("refused")?;
            return send(server, link, Kind::Sealed, &reply).await;
        }
    }

    async fn send_status(
        &self,
        session: &mut Session,
        server: &Server<'_>,
        link: &Link<'_, '_>,
    ) -> Result<(), Reason> {
        let (status, jammed) = lock::status_and_jam();
        let sealed = session
            .status(status, jammed, &mut self.access.borrow_mut(), &mut ChipRng)
            .ok_or("refused")?;
        send(server, link, Kind::Sealed, &sealed).await
    }
}

/// Advertise the service until a phone connects.
async fn advertise<'p, C: Controller>(
    peripheral: &mut Peripheral<'p, C, Pool>,
    name: &[u8],
    pairing: bool,
) -> Result<Option<Connection<'p, Pool>>, Reason> {
    const FULL: Reason = "the advertisement is too long";
    let mut adv_data = [0; 31];
    let adv_len = AdStructure::encode_slice(
        &[
            AdStructure::Flags(LE_GENERAL_DISCOVERABLE | BR_EDR_NOT_SUPPORTED),
            AdStructure::CompleteServiceUuids128(&[SERVICE_UUID.to_le_bytes()]),
            AdStructure::ManufacturerSpecificData {
                company_identifier: FLAGS_COMPANY,
                payload: &[if pairing { FLAG_PAIRING } else { 0 }],
            },
        ],
        &mut adv_data,
    )
    .map_err(|_| FULL)?;
    let mut scan_data = [0; 31];
    let scan_len =
        AdStructure::encode_slice(&[AdStructure::CompleteLocalName(name)], &mut scan_data)
            .map_err(|_| FULL)?;
    let advertiser = peripheral
        .advertise(
            &AdvertisementParameters {
                // Matter has the other address.
                own_addr_kind: Some(AddrKind::PUBLIC),
                ..Default::default()
            },
            Advertisement::ConnectableScannableUndirected {
                adv_data: &adv_data[..adv_len],
                scan_data: &scan_data[..scan_len],
            },
        )
        .await
        .map_err(|_| "could not advertise")?;
    match advertiser.accept().await {
        Ok(connection) => Ok(Some(connection)),
        Err(_) => Err("could not accept a connection"),
    }
}

/// Send a message in pieces that fit this connection.
async fn send(
    server: &Server<'_>,
    link: &Link<'_, '_>,
    kind: Kind,
    message: &[u8],
) -> Result<(), Reason> {
    let piece_len = usize::from(link.raw().att_mtu()) - NOTIFY_OVERHEAD;
    for piece in pieces(kind, message, piece_len) {
        server
            .lock
            .from_lock
            .notify_raw(link, &piece, false)
            .await
            .map_err(|_| "could not send")?;
    }
    Ok(())
}

async fn hang_up(link: &Link<'_, '_>) {
    if link.raw().is_connected() {
        link.raw().disconnect();
        while !matches!(link.next().await, GattConnectionEvent::Disconnected { .. }) {}
    }
}
