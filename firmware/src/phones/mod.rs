//! Enrolled phones over Bluetooth.
//!
//! The rules, the encryption and the records live in
//! [`smart_lock_core::access`]. This module gives them the radio, the flash,
//! the time, random numbers and the button.

pub mod calculate;
mod service;

use core::cell::{Cell, RefCell};

use defmt::{error, info, warn};
use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::mutex::{Mutex, MutexGuard};
use embassy_time::{Duration, Instant, Timer};
use smart_lock_core::access::crypto::PairingCode;
use smart_lock_core::access::flash::{FlashRecords, size_for};
use smart_lock_core::access::phones::{Access, MAX_PHONES};
use smart_lock_core::access::session::Job;
use smart_lock_core::access::storage::StorageKey;
use trouble_host::prelude::{DefaultPacketPool, HostResources};

use crate::components::button::BUTTON_PAIRING_SIGNAL;
use crate::components::led::{StatusIndication, show_status_with_fallback};
use crate::components::{ComponentRegistry, lock};
use crate::flash::{self, Partition, SharedFlash};
use crate::random::ChipRng;

pub use smart_lock_core::ble::MAX_CONNECTIONS;

/// How long phones or Matter may advertise while the other one waits.
const AIR_SLICE: Duration = Duration::from_secs(3);
/// How often the end of the pairing window is checked.
const WINDOW_POLL: Duration = Duration::from_millis(250);
/// Time for the connected phones to be disconnected before pairing opens.
const HANG_UP_TIME: Duration = Duration::from_millis(500);

/// Bluetooth memory for the phones and one Matter pairing, with two channels
/// for each connection.
pub type BleResources =
    HostResources<DefaultPacketPool, { MAX_CONNECTIONS + 1 }, { 2 * (MAX_CONNECTIONS + 1) }>;

fn now_ms() -> u64 {
    Instant::now().as_millis()
}

/// Decides who may advertise. The radio can advertise one thing at a time.
///
/// Phones have the radio, except while Matter waits to be paired. Then they
/// take turns.
pub struct Air {
    turn: Mutex<NoopRawMutex, ()>,
    matter_waits: Cell<bool>,
}

impl Air {
    /// Nobody advertises yet.
    pub const fn new() -> Self {
        Self {
            turn: Mutex::new(()),
            matter_waits: Cell::new(false),
        }
    }

    /// Wait until Matter may advertise. It must give the turn back.
    pub async fn matter_turn(&self) -> MutexGuard<'_, NoopRawMutex, ()> {
        self.matter_waits.set(true);
        let turn = self.turn.lock().await;
        self.matter_waits.set(false);
        turn
    }

    /// Let the phones advertise for one slice.
    pub async fn matter_pause(&self) {
        Timer::after(AIR_SLICE).await;
    }

    /// Wait until the one who advertises has had a slice.
    pub async fn slice(&self) {
        Timer::after(AIR_SLICE).await;
    }
}

impl Default for Air {
    fn default() -> Self {
        Self::new()
    }
}

/// The enrolled phones and their connections.
pub struct Phones {
    registry: &'static ComponentRegistry,
    access: RefCell<Access<FlashRecords<Partition>>>,
    /// Goes up when all connected phones must leave.
    hang_ups: Cell<u32>,
    connected: Cell<usize>,
}

impl Phones {
    /// Load the phones, or make new keys and a setup code on an empty lock.
    ///
    /// Bluetooth must be on, so that the random numbers are good. `None` means
    /// that phones can't be used. The button and Matter don't depend on them.
    pub async fn load(registry: &'static ComponentRegistry, flash: SharedFlash) -> Option<Self> {
        const {
            assert!(
                size_for(1 + MAX_PHONES) == 0x22000,
                "partitions.csv must match"
            )
        };
        let mut records = FlashRecords::new(flash.partition(flash::PHONES)?);
        let loaded = match Access::needs_keys(&mut records) {
            Ok(needs_keys) => {
                let new_keys = if needs_keys {
                    info!("PHONES: first start, making this lock's keys");
                    calculate::run(Job::make_keys()).await.into_keys()
                } else {
                    None
                };
                Access::load(records, StorageKey::DEVELOPMENT, new_keys, &mut ChipRng)
            }
            Err(reason) => Err(reason),
        };
        match loaded {
            Ok(access) => Some(Self {
                registry,
                access: RefCell::new(access),
                hang_ups: Cell::new(0),
                connected: Cell::new(0),
            }),
            Err(reason) => {
                error!(
                    "The lock's keys can't be read, so phones can't connect: {}. Erase the lock over USB to start again.",
                    reason
                );
                None
            }
        }
    }

    /// Phones that are connected now, accepted or not.
    pub fn connected(&self) -> usize {
        self.connected.get()
    }

    /// Log how many phones there are, and the setup code if there are none.
    pub async fn introduce(&self) {
        let (count, protected, code) = {
            let access = self.access.borrow();
            let count = access.phones().count();
            (count, access.is_protected(), access.setup_code())
        };
        info!("PHONES: {} enrolled", count);
        if !protected {
            warn!("PHONES: development lock, its stored keys are NOT protected");
        }
        if count == 0 {
            info!("PHONES: hold the button for 3 s, then use this setup code:");
            log_code(&code).await;
        }
    }

    /// The button was held for 10 seconds: forget all phones and invites.
    pub fn forget(&self) {
        warn!("Button reset: forgetting all phones");
        if let Err(reason) = self.access.borrow_mut().forget_phones(&mut ChipRng) {
            error!("PHONES: could not forget them: {}", reason);
        }
    }

    /// Open the pairing window after each 3-second hold. Never returns.
    async fn watch_button(&self) -> ! {
        // A hold from before Bluetooth was ready doesn't count.
        BUTTON_PAIRING_SIGNAL.reset();
        loop {
            BUTTON_PAIRING_SIGNAL.wait().await;
            self.hang_ups.set(self.hang_ups.get().wrapping_add(1));
            Timer::after(HANG_UP_TIME).await;
            self.access.borrow_mut().open_window(now_ms());
            info!("PHONES: pairing with the setup code is open for 60 s");
            show_status_with_fallback(self.registry, StatusIndication::Pairing);

            while self.access.borrow().window_open(now_ms()) {
                match select(BUTTON_PAIRING_SIGNAL.wait(), Timer::after(WINDOW_POLL)).await {
                    Either::First(()) => {
                        // Held again: start over.
                        BUTTON_PAIRING_SIGNAL.signal(());
                        break;
                    }
                    Either::Second(()) => {}
                }
            }
            info!("PHONES: pairing with the setup code is closed");
            lock::show_current_status(self.registry);
        }
    }
}

/// Log a code as text and as a QR code, slowly enough for the USB log.
#[allow(
    clippy::large_stack_frames,
    reason = "draws the QR code once, at start-up"
)]
async fn log_code(code: &PairingCode) {
    use alloc::string::String;
    use qrcodegen_no_heap::{Mask, QrCode, QrCodeEcc, Version};

    const VERSION: Version = Version::new(6);
    const BUFFER: usize = VERSION.buffer_len();

    let text = code.to_text();
    info!("SETUP CODE: {}", text.as_str());
    let mut work = alloc::vec![0; BUFFER];
    let mut out = alloc::vec![0; BUFFER];
    let qr = QrCode::encode_text(
        &text,
        &mut work,
        &mut out,
        QrCodeEcc::Low,
        Version::MIN,
        VERSION,
        Some(Mask::new(0)),
        false,
    );
    let Ok(qr) = qr else { return };
    // Two rows of the code fit in one line of text. Light parts are drawn, for
    // terminals with a dark background.
    for y in (-2..qr.size() + 2).step_by(2) {
        let line: String = (-2..qr.size() + 2)
            .map(|x| match (qr.get_module(x, y), qr.get_module(x, y + 1)) {
                (false, false) => '█',
                (false, true) => '▀',
                (true, false) => '▄',
                (true, true) => ' ',
            })
            .collect();
        info!("{}", line.as_str());
        Timer::after_millis(20).await;
    }
}
