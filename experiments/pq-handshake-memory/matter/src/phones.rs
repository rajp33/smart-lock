//! A stand-in for the new Bluetooth service: the real message sizes, with public test keys.
//!
//! A phone sends the recorded hello, gets a reply of the real size, and sends the recorded
//! signatures. It can't control anything.

extern crate alloc;

use alloc::vec::Vec;

use embassy_futures::join::join3;
use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::mutex::Mutex;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use log::{info, warn};
use trouble_host::att::{AttClient, AttCmd, AttReq};
use trouble_host::prelude::*;

use crate::worker::{self, Job};

/// More pieces of the same message follow.
const MORE: u8 = 0x80;
/// Message types, with the exact size of each.
const HELLO: (u8, usize) = (1, 2328);
const REPLY: u8 = 2;
const PROVE: (u8, usize) = (3, 3389);
const ACCEPTED: u8 = 4;

/// Time to finish the handshake.
const HANDSHAKE_LIMIT: Duration = Duration::from_secs(10);
/// Time an accepted phone may stay silent.
const IDLE_LIMIT: Duration = Duration::from_secs(60);

type Pool = DefaultPacketPool;

#[gatt_server]
struct Server {
    lock: LockService,
}

#[gatt_service(uuid = "4db54a1d-8b4d-4962-9026-9c064f60ffd4")]
struct LockService {
    #[characteristic(
        uuid = "c275b3a7-4aeb-4042-8393-bf288f73925f",
        write,
        write_without_response
    )]
    to_lock: [u8; 0],
    #[characteristic(uuid = "ee8d4c6f-1c23-4e72-a829-d77853079987", notify)]
    from_lock: [u8; 0],
}

/// Serve up to three phones at once. `ready` completes when advertising may start.
pub async fn serve<C: Controller>(peripheral: Peripheral<'_, C, Pool>, ready: impl Future) {
    ready.await;
    let server = Server::new_with_config(GapConfig::Peripheral(PeripheralConfig {
        name: "PQ test",
        appearance: &appearance::power_device::GENERIC_POWER_DEVICE,
    }))
    .expect("the service fits its table");
    let peripheral = Mutex::<NoopRawMutex, _>::new(peripheral);
    join3(
        slot(1, &peripheral, &server),
        slot(2, &peripheral, &server),
        slot(3, &peripheral, &server),
    )
    .await;
}

async fn slot<C: Controller>(
    number: u8,
    peripheral: &Mutex<NoopRawMutex, Peripheral<'_, C, Pool>>,
    server: &Server<'_>,
) {
    loop {
        // Only one slot advertises at a time.
        let accepted = async { advertise(&mut *peripheral.lock().await).await };
        let Some(connection) = accepted.await else {
            warn!("PHONE {number}: could not advertise, trying again");
            Timer::after(Duration::from_secs(1)).await;
            continue;
        };
        info!("PHONE {number}: connected");
        match connection.with_attribute_server(server) {
            Ok(connection) => {
                let reason = phone(number, server, &connection).await;
                info!("PHONE {number}: {reason}");
                hang_up(&connection).await;
            }
            Err(_) => warn!("PHONE {number}: the service did not start"),
        }
    }
}

async fn advertise<'p, C: Controller>(
    peripheral: &mut Peripheral<'p, C, Pool>,
) -> Option<Connection<'p, Pool>> {
    let uuid: [u8; 16] = 0x4db54a1d_8b4d_4962_9026_9c064f60ffd4_u128.to_le_bytes();
    let mut data = [0; 31];
    let length = AdStructure::encode_slice(
        &[
            AdStructure::Flags(LE_GENERAL_DISCOVERABLE | BR_EDR_NOT_SUPPORTED),
            AdStructure::CompleteServiceUuids128(&[uuid]),
            AdStructure::CompleteLocalName(b"PQ test"),
        ],
        &mut data,
    )
    .ok()?;
    let advertiser = peripheral
        .advertise(
            &Default::default(),
            Advertisement::ConnectableScannableUndirected {
                adv_data: &data[..length],
                scan_data: &[],
            },
        )
        .await
        .ok()?;
    advertiser.accept().await.ok()
}

/// Talk to one phone until it leaves or breaks a rule. Returns why it ended.
async fn phone(
    number: u8,
    server: &Server<'_>,
    connection: &GattConnection<'_, '_, Pool>,
) -> &'static str {
    let start = Instant::now();
    let handshake = async {
        let hello = receive(server, connection, HELLO).await?;
        let received = start.elapsed().as_millis();
        let reply = worker::run(Job::Hello(hello))
            .await
            .ok_or("hello refused")?;
        send(server, connection, REPLY, &reply).await?;
        let signatures = receive(server, connection, PROVE).await?;
        worker::run(Job::Prove(signatures))
            .await
            .ok_or("signatures refused")?;
        send(server, connection, ACCEPTED, &[]).await?;
        Ok::<_, &'static str>(received)
    };
    match with_timeout(HANDSHAKE_LIMIT, handshake).await {
        Ok(Ok(received)) => info!(
            "PHONE {number}: ACCEPTED {} ms after connecting, hello complete at {received} ms, piece size {}",
            start.elapsed().as_millis(),
            piece_size(connection)
        ),
        Ok(Err(reason)) => return reason,
        Err(_) => return "took too long",
    }
    // An accepted phone may stay, so that several can be connected during a handshake.
    match select(wait_for_disconnect(connection), Timer::after(IDLE_LIMIT)).await {
        Either::First(()) => "disconnected",
        Either::Second(()) => "idle for 60 seconds",
    }
}

fn piece_size(connection: &GattConnection<'_, '_, Pool>) -> usize {
    usize::from(connection.raw().att_mtu()).saturating_sub(4)
}

/// Collect one message of exactly the expected type and size.
async fn receive(
    server: &Server<'_>,
    connection: &GattConnection<'_, '_, Pool>,
    (kind, size): (u8, usize),
) -> Result<Vec<u8>, &'static str> {
    let mut message = Vec::with_capacity(size);
    loop {
        let event = match connection.next().await {
            GattConnectionEvent::Disconnected { .. } => return Err("disconnected"),
            GattConnectionEvent::Gatt { event } => event,
            _ => continue,
        };
        let mut done = false;
        let reply = match event {
            GattEvent::Write(event) if event.handle() == server.lock.to_lock.handle => {
                if let AttClient::Request(AttReq::Write { data, .. })
                | AttClient::Command(AttCmd::Write { data, .. }) = event.payload().incoming()
                {
                    let (&head, piece) = data.split_first().ok_or("empty piece")?;
                    if head & !MORE != kind || message.len() + piece.len() > size {
                        return Err("wrong message");
                    }
                    message.extend_from_slice(piece);
                    done = head & MORE == 0;
                }
                // The piece is not stored in the service's own table.
                event.accept_unprocessed()
            }
            event => event.accept(),
        };
        if let Ok(reply) = reply {
            reply.send().await;
        }
        if done {
            return if message.len() == size {
                Ok(message)
            } else {
                Err("wrong size")
            };
        }
    }
}

async fn send(
    server: &Server<'_>,
    connection: &GattConnection<'_, '_, Pool>,
    kind: u8,
    message: &[u8],
) -> Result<(), &'static str> {
    let mut piece = Vec::with_capacity(piece_size(connection) + 1);
    let mut rest = message;
    loop {
        let (now, later) = rest.split_at(rest.len().min(piece_size(connection)));
        piece.clear();
        piece.push(if later.is_empty() { kind } else { kind | MORE });
        piece.extend_from_slice(now);
        server
            .lock
            .from_lock
            .notify_raw(connection, &piece, false)
            .await
            .map_err(|_| "could not send")?;
        if later.is_empty() {
            return Ok(());
        }
        rest = later;
    }
}

async fn wait_for_disconnect(connection: &GattConnection<'_, '_, Pool>) {
    loop {
        match connection.next().await {
            GattConnectionEvent::Disconnected { .. } => return,
            GattConnectionEvent::Gatt { event } => {
                if let Ok(reply) = event.accept() {
                    reply.send().await;
                }
            }
            _ => {}
        }
    }
}

async fn hang_up(connection: &GattConnection<'_, '_, Pool>) {
    if connection.raw().is_connected() {
        connection.raw().disconnect();
        wait_for_disconnect(connection).await;
    }
}
