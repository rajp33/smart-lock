//! Starts everything that is wireless: Bluetooth for phones, and Matter.
//!
//! There is one Bluetooth stack. Phones and Matter pairing share it.

use core::pin::pin;

use defmt::{error, info, warn};
use embassy_futures::select::{select, select4};
use embassy_time::{Duration, Timer};
#[cfg(feature = "matter")]
use esp_hal::peripherals::WIFI;
use esp_hal::peripherals::{ADC1, BT, FLASH, RNG};
use esp_hal::rng::TrngSource;
use esp_radio::ble::controller::BleConnector;
use static_cell::StaticCell;
use trouble_host::prelude::{Address, ExternalController, HostResources};

use crate::components::button::BUTTON_RESET_SIGNAL;
use crate::components::{ComponentRegistry, lock};
use crate::flash::SharedFlash;
use crate::phones::{Air, BleResources, Phones, calculate};
use crate::stack_usage;

/// Commands that the Bluetooth stack may have open at once.
const COMMAND_SLOTS: usize = 20;
/// How often free memory is logged.
const MEMORY_LOG_INTERVAL: Duration = Duration::from_secs(10);

static BLE: StaticCell<BleResources> = StaticCell::new();

/// The chip parts that wireless features need.
pub struct RadioPeripherals {
    /// Wi-Fi radio.
    #[cfg(feature = "matter")]
    pub wifi: WIFI<'static>,
    /// Bluetooth radio.
    pub bt: BT<'static>,
    /// Flash, for keys, phones and homes.
    pub flash: FLASH<'static>,
    /// Random number generator.
    pub rng: RNG<'static>,
    /// Converter whose noise feeds the random number generator.
    pub adc1: ADC1<'static>,
}

/// Run the wireless features until the button reset or an error, then restart.
///
/// The button and the servo have their own tasks and don't depend on this. If
/// something can't start, this waits instead of restarting, so they keep working.
#[allow(
    clippy::large_stack_frames,
    reason = "sets up the whole stack once, on the main task"
)]
pub async fn run(registry: &'static ComponentRegistry, peripherals: RadioPeripherals) -> ! {
    // The true random source must stay alive while keys are made.
    let _trng_source = TrngSource::new(peripherals.rng, peripherals.adc1);
    calculate::start();

    let connector = match BleConnector::new(peripherals.bt, Default::default()) {
        Ok(connector) => connector,
        Err(reason) => {
            error!(
                "Bluetooth can't start. Only the button works: {}",
                defmt::Debug2Format(&reason)
            );
            core::future::pending().await
        }
    };
    let ble = trouble_host::new(
        ExternalController::<_, COMMAND_SLOTS>::new(connector),
        BLE.init_with(HostResources::new),
    )
    .set_random_address(matter_address())
    .build();
    let mut runner = ble.runner();
    let bluetooth = pin!(async {
        while runner.run().await.is_ok() {}
        error!("Bluetooth stopped");
        Timer::after(Duration::from_secs(10)).await;
    });

    let flash = SharedFlash::new(peripherals.flash);
    let phones = match flash {
        Some(flash) => Phones::load(registry, flash).await,
        None => None,
    };
    let phones = phones.as_ref();
    let air = Air::new();
    let serve = pin!(async {
        if let Some(phones) = phones {
            phones.introduce().await;
            phones.serve(ble.peripheral(), &air).await;
        }
        core::future::pending::<()>().await;
    });

    #[cfg(feature = "matter")]
    let homes = pin!(async {
        if let Some(flash) = flash {
            crate::matter::run(registry, peripherals.wifi, flash, &ble, &air, phones).await;
        } else {
            reset_requested(phones).await;
        }
    });
    #[cfg(not(feature = "matter"))]
    let homes = pin!(reset_requested(phones));

    select(
        select4(bluetooth, serve, homes, log_free_memory()),
        core::future::pending::<()>(),
    )
    .await;

    // Let a movement that is under way finish before the restart cuts it off.
    while lock::is_moving() {
        Timer::after_millis(20).await;
    }
    warn!("Restarting");
    esp_hal::system::software_reset()
}

/// The Bluetooth address that Matter pairing uses. It stays the same for a lock.
///
/// Phones use the chip's own address. With a single address, a phone that finds
/// the lock could connect in Matter's turn and find the wrong service.
fn matter_address() -> Address {
    let mut address: [u8; 6] = esp_hal::efuse::base_mac_address()
        .as_bytes()
        .try_into()
        .expect("6-byte address");
    address.reverse();
    address[5] |= 0xC0; // Marks a random address that doesn't change
    Address::random(address)
}

/// Wait for the 10-second hold, then stop all requests and forget the phones.
pub async fn reset_requested(phones: Option<&Phones>) {
    BUTTON_RESET_SIGNAL.wait().await;
    lock::begin_reset();
    if let Some(phones) = phones {
        phones.forget();
    }
}

/// Logs free heap and never-used stack. Never returns.
async fn log_free_memory() {
    loop {
        Timer::after(MEMORY_LOG_INTERVAL).await;
        let heap = esp_alloc::HEAP.stats();
        let (stack_size, stack_unused) = stack_usage::usage();
        let (slowest, calculate_unused) = calculate::usage();
        info!(
            "MEMORY: heap free {} of {} now, {} at the lowest; main stack never used {} of {}; calculation stack never used {} of {}, slowest {} us",
            heap.size - heap.current_usage,
            heap.size,
            heap.size - heap.max_usage,
            stack_unused,
            stack_size,
            calculate_unused,
            calculate::STACK_SIZE,
            slowest
        );
    }
}
