#![no_std]
#![no_main]
#![cfg_attr(feature = "matter", recursion_limit = "256")]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use defmt::{info, warn};
use embassy_executor::{SpawnError, SpawnToken, Spawner};
use embassy_time::{Duration, Timer};
use esp_hal::clock::CpuClock;
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::ledc::Ledc;
use esp_hal::rmt::{Rmt, RmtConfig};
use esp_hal::spi::Mode;
use esp_hal::spi::master::{Config as SpiConfig, Spi};
use esp_hal::time::Rate;
use esp_hal::timer::timg::TimerGroup;
#[cfg(feature = "open-bluetooth")]
use esp_radio::ble::controller::BleConnector;
#[cfg(feature = "open-bluetooth")]
use esp_radio::wifi::WifiController;
use smart_lock::components::{
    ComponentRegistry,
    button::{button_task, probe_button},
    led::{led_task, probe_led},
    lock::{lock_task, show_current_status},
    nfc::{nfc_task, probe_nfc},
    position::PositionSwitches,
    servo::probe_servo,
    uwb::{probe_uwb, uwb_task},
};
use smart_lock_core::ComponentId;
use static_cell::StaticCell;

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    defmt::error!("PANIC: {}", defmt::Debug2Format(info));
    // Restarting stops the servo and brings the button back. It never moves the lock.
    esp_hal::system::software_reset()
}

extern crate alloc;

// This creates a default app-descriptor required by the esp-idf bootloader.
esp_bootloader_esp_idf::esp_app_desc!();

/// Heap of Matter builds, besides the memory taken over from the bootloader.
#[cfg(feature = "matter")]
const MATTER_HEAP: usize = 136 * 1024;

// Static storage for the component registry
static REGISTRY: StaticCell<ComponentRegistry> = StaticCell::new();

// Static storage for LEDC (needed for servo timer lifetime)
static LEDC: StaticCell<Ledc<'static>> = StaticCell::new();
static RMT: StaticCell<Rmt<'static, esp_hal::Blocking>> = StaticCell::new();

fn spawn<S>(spawner: &Spawner, task: Result<SpawnToken<S>, SpawnError>) {
    match task {
        Ok(token) => spawner.spawn(token),
        Err(e) => warn!("Task spawn failed: {:?}", defmt::Debug2Format(&e)),
    }
}

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    // SAFETY: first thing on the main stack, before the scheduler starts.
    #[cfg(feature = "matter")]
    unsafe {
        smart_lock::stack_usage::paint()
    };
    #[cfg(not(feature = "matter"))]
    rtt_target::rtt_init_defmt!();
    // Large enough to hold the pairing QR code, which is logged in one burst.
    #[cfg(feature = "matter")]
    rtt_target::rtt_init_defmt!(rtt_target::ChannelMode::NoBlockSkip, 4096);

    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 65536);
    // COEX needs more RAM - so we've added some more
    #[cfg(not(feature = "matter"))]
    esp_alloc::heap_allocator!(size: 64 * 1024);
    // Matter leaves most of the main stack unused, so the heap takes that memory.
    #[cfg(feature = "matter")]
    esp_alloc::heap_allocator!(size: MATTER_HEAP);

    // Initialize esp-rtos and Embassy time driver
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0);

    info!("Embassy time driver initialized!");

    // Give the scheduler time to fully initialize
    Timer::after(Duration::from_millis(100)).await;

    #[cfg(feature = "open-bluetooth")]
    let (_wifi_controller, connector) = {
        info!("About to initialize WiFi controller...");
        let wifi_controller = WifiController::new(peripherals.WIFI, Default::default())
            .expect("Failed to initialize Wi-Fi controller");
        info!("About to initialize BLE connector...");
        let connector = BleConnector::new(peripherals.BT, Default::default())
            .expect("Failed to initialize BLE connector");
        info!("WiFi and BLE fully initialized!");
        (wifi_controller, connector)
    };

    // Initialize component registry
    let registry = REGISTRY.init(ComponentRegistry::new());
    info!("Component registry initialized");

    // ========== PROBE COMPONENTS ==========

    // Probe for button on GPIO0
    // Note: On ESP32-C6 DevKit, boot button is GPIO9 but that's used for UWB IRQ
    // Wire an external button between GPIO0 and GND
    info!("Probing for button on GPIO0...");
    let button_handle = probe_button(peripherals.GPIO0);
    if button_handle.is_some() {
        registry.mark_available(ComponentId::Button);
        info!("Button detected on GPIO0");
    } else {
        info!("Button not detected on GPIO0");
    }

    // Probe for LED on GPIO2
    info!("Probing for LED on GPIO2...");
    let rmt = RMT.init(
        Rmt::new(
            peripherals.RMT,
            RmtConfig::default().with_frequency(Rate::from_mhz(80)),
        )
        .unwrap(),
    );
    let led_handle = probe_led(rmt, peripherals.RMT_CH0, peripherals.GPIO2);
    if led_handle.is_some() {
        registry.mark_available(ComponentId::Led);
        info!("LED interface configured on GPIO2; physical presence is not detectable");
    } else {
        info!("LED not detected on GPIO2");
    }

    // Probe for servo on GPIO22 (LEDC PWM)
    info!("Probing for servo on GPIO22...");
    let ledc = LEDC.init(Ledc::new(peripherals.LEDC));
    let servo_handle = probe_servo(ledc, peripherals.GPIO22);
    if servo_handle.is_some() {
        registry.mark_available(ComponentId::Servo);
        info!("Servo interface configured on GPIO22; physical presence is not detectable");
    } else {
        info!("Servo not detected on GPIO22");
    }

    // Probe for PN532 NFC on I2C (GPIO18 SDA, GPIO19 SCL)
    info!("Probing for PN532 NFC on I2C (GPIO18/19)...");
    let i2c_config = I2cConfig::default().with_frequency(Rate::from_khz(100));
    let i2c = I2c::new(peripherals.I2C0, i2c_config)
        .unwrap()
        .with_sda(peripherals.GPIO18)
        .with_scl(peripherals.GPIO19);
    let nfc_handle = probe_nfc(i2c);
    if nfc_handle.is_some() {
        registry.mark_available(ComponentId::Nfc);
        info!("PN532 NFC detected");
    } else {
        info!("PN532 NFC not detected");
    }

    // Probe for DW3000 UWB on SPI (GPIO4-9)
    info!("Probing for DW3000 UWB on SPI (GPIO4-9)...");
    let spi_config = SpiConfig::default()
        .with_frequency(Rate::from_mhz(4))
        .with_mode(Mode::_0);
    let spi = Spi::new(peripherals.SPI2, spi_config)
        .unwrap()
        .with_sck(peripherals.GPIO4)
        .with_miso(peripherals.GPIO5)
        .with_mosi(peripherals.GPIO6);
    let uwb_handle = probe_uwb(
        spi,
        peripherals.GPIO7, // CS
        peripherals.GPIO8, // RST
        peripherals.GPIO9, // IRQ
    );
    if uwb_handle.is_some() {
        registry.mark_available(ComponentId::Uwb);
        info!("DW3000 UWB detected");
    } else {
        info!("DW3000 UWB not detected");
    }

    // ========== SPAWN TASKS ==========

    if let Some(handle) = button_handle {
        spawn(&spawner, button_task(registry, handle));
    }
    if let Some(handle) = led_handle {
        spawn(&spawner, led_task(registry, handle));
    }
    // Thumb-turn switches: GPIO20 at the locked end, GPIO21 at the unlocked end
    let switches = PositionSwitches::new(peripherals.GPIO20, peripherals.GPIO21);
    spawn(&spawner, lock_task(registry, servo_handle, switches));
    if let Some(handle) = nfc_handle {
        spawn(&spawner, nfc_task(registry, handle));
    }
    if let Some(handle) = uwb_handle {
        spawn(&spawner, uwb_task(registry, handle));
    }
    #[cfg(feature = "open-bluetooth")]
    spawn(
        &spawner,
        smart_lock::ble::ble_gatt_task(registry, connector),
    );

    // Log component summary
    let status = registry.status();
    info!(
        "Available interfaces: Button={}, LED={}, Servo={}, NFC={}, UWB={}",
        status.button,
        status.led.is_some(),
        status.servo,
        status.nfc,
        status.uwb
    );

    // The servo doesn't move at start-up. The position comes from the switches.
    show_current_status(registry);

    info!("Initialization complete. Press button to lock or unlock.");

    #[cfg(feature = "matter")]
    smart_lock::matter::run(
        registry,
        smart_lock::matter::MatterPeripherals {
            wifi: peripherals.WIFI,
            bt: peripherals.BT,
            flash: peripherals.FLASH,
            rng: peripherals.RNG,
            adc1: peripherals.ADC1,
        },
    )
    .await;

    // Main loop - just keep alive, button task handles lock toggling
    #[cfg(not(feature = "matter"))]
    loop {
        Timer::after(Duration::from_secs(60)).await;
    }
}
