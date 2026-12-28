//! Bench test: does the quantum-safe handshake fit in memory beside Matter, Wi-Fi and
//! Bluetooth, and how long does a whole connection take from a real browser?
//!
//! It runs the pretend light from `matter-light-test`, one Bluetooth stack shared by Matter
//! pairing and three phones, and the handshake in a thread of its own.
//!
//! It drives no output pins, so the servo, NFC reader and UWB radio are left alone. It uses
//! Matter's public test identity and public test keys, so it must never be used on a real lock.
//!
//! Adapted from the `light_wifi_persistent` and `light_wifi_ble_central` examples of
//! `rs-matter-embassy` (MIT OR Apache-2.0, <https://github.com/sysgrok/rs-matter-embassy>).
#![no_std]
#![no_main]
#![recursion_limit = "256"]

mod phones;
mod stack;
mod worker;

use core::pin::pin;
use core::sync::atomic::{AtomicU32, Ordering};

use embassy_embedded_hal::adapter::BlockingAsync;
use embassy_executor::Spawner;
use embassy_time::Instant;
use esp_bootloader_esp_idf::partitions::{
    DataPartitionSubType, PARTITION_TABLE_MAX_LEN, PartitionType, read_partition_table,
};
use esp_hal::Blocking;
use esp_hal::clock::CpuClock;
use esp_hal::flash::Flash;
use esp_hal::gpio::{Input, InputConfig, Pull};
use esp_hal::ram;
use esp_hal::timer::timg::TimerGroup;
use esp_radio::ble::controller::BleConnector;
use esp_radio::wifi::{ControllerConfig, Interface};
use log::{error, info, warn};
use rs_matter_embassy::ble::{TroubleBtpGattService, TroubleBtpGattServiceContext};
use rs_matter_embassy::enet::EnetLegacyDriver;
use rs_matter_embassy::enet::net::StaticPool;
use rs_matter_embassy::matter::crypto::{Crypto, default_crypto};
use rs_matter_embassy::matter::dm::clusters::app::on_off::test::TestOnOffDeviceLogic;
use rs_matter_embassy::matter::dm::clusters::app::on_off::{self, EffectVariantEnum, OnOffHooks};
use rs_matter_embassy::matter::dm::clusters::desc::{self, ClusterHandler as _};
use rs_matter_embassy::matter::dm::devices::DEV_TYPE_ON_OFF_LIGHT;
use rs_matter_embassy::matter::dm::devices::test::{
    DAC_PRIVKEY, TEST_DEV_ATT, TEST_DEV_COMM, TEST_DEV_DET,
};
use rs_matter_embassy::matter::dm::endpoints::ROOT_ENDPOINT_ID;
use rs_matter_embassy::matter::dm::{Async, Cluster, Dataver, EmptyHandler, Endpoint, Node};
use rs_matter_embassy::matter::error::Error;
use rs_matter_embassy::matter::persist::{KvBlobStore, VENDOR_KEYS_START};
use rs_matter_embassy::matter::utils::futures::{Coalesce, Either, select, select3, select4};
use rs_matter_embassy::matter::utils::init::InitMaybeUninit;
use rs_matter_embassy::matter::utils::timers::Timer;
use rs_matter_embassy::matter::{clusters, devices};
use rs_matter_embassy::persist::SeqMapKvBlobStore;
use rs_matter_embassy::rand::reseeding_csprng;
use rs_matter_embassy::stack::MatterStack;
use rs_matter_embassy::stack::wireless::BTP_BUMP_SIZE;
use rs_matter_embassy::wifi::esp::EspWifiController;
use rs_matter_embassy::wireless::esp::create_wifi_controller;
use rs_matter_embassy::wireless::{
    EmbassyWifi, EmbassyWifiNetwork, PreexistingGatt, PreexistingWifiRadio,
};
use static_cell::{ConstStaticCell, StaticCell};
use tinyrlibc as _;
use trouble_host::prelude::{DefaultPacketPool, ExternalController, HostResources};
use worker::Job;

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    error!("PANIC: {info}");
    loop {}
}

esp_bootloader_esp_idf::esp_app_desc!();

/// Memory for the futures `rs-matter-stack` creates while running. Same as the upstream example.
const BUMP_SIZE: usize = 22_000 + BTP_BUMP_SIZE;

/// Heap for Wi-Fi, Bluetooth, certificate parsing and the handshake. The light test had 100 KB
/// and left most of the main stack unused, so this takes some of that.
const HEAP_SIZE: usize = 160 * 1024;

/// Part of the heap that reuses memory the bootloader no longer needs.
const RECLAIMED_RAM: usize = esp_bootloader_esp_idf::RECLAIMED_MEMORY_SIZE;

/// How long the button must be held to forget all pairings.
const RESET_SECS: u64 = 10;

/// How often free memory is logged.
const MEMORY_LOG_SECS: u64 = 10;

/// Pause between two practice handshakes.
const PRACTICE_SECS: u64 = 3;

/// The latest a timer has fired while a handshake was calculated.
static LONGEST_DELAY_US: AtomicU32 = AtomicU32::new(0);

/// Endpoint 0 holds Matter's own clusters, so the light is endpoint 1.
const LIGHT_ENDPOINT_ID: u16 = 1;

/// What this device looks like to a Matter controller.
const NODE: Node = Node {
    endpoints: &[
        MatterStack::<0, EmbassyWifiNetwork>::wifi_root_endpoint(),
        Endpoint::new(
            LIGHT_ENDPOINT_ID,
            devices!(DEV_TYPE_ON_OFF_LIGHT),
            clusters!(desc::DescHandler::CLUSTER, LoggedLight::CLUSTER),
        ),
    ],
};

/// Packet buffers of the network stack.
static POOL: ConstStaticCell<StaticPool> = ConstStaticCell::new(StaticPool::new());

/// The Matter stack is too large for the program stack, so it lives here.
static STACK: StaticCell<MatterStack<BUMP_SIZE, EmbassyWifiNetwork>> = StaticCell::new();

/// One Bluetooth connection for Matter pairing and three for phones, with two channels each.
type BleResources = HostResources<DefaultPacketPool, 4, 8>;

static BLE_RESOURCES: StaticCell<BleResources> = StaticCell::new();

/// The state of Matter's pairing service.
static BTP: ConstStaticCell<TroubleBtpGattServiceContext> =
    ConstStaticCell::new(TroubleBtpGattServiceContext::new());

/// A light that only writes its state to the log.
struct LoggedLight;

impl OnOffHooks for LoggedLight {
    const CLUSTER: Cluster<'static> = TestOnOffDeviceLogic::CLUSTER;

    fn set_on_off(&self, on: bool) {
        info!("LIGHT IS {}", if on { "ON" } else { "OFF" });
    }

    async fn handle_off_with_effect(&self, _effect: EffectVariantEnum) {}
}

#[allow(
    clippy::large_stack_frames,
    reason = "main sets up the whole stack once, as in firmware/"
)]
#[esp_rtos::main]
async fn main(_spawner: Spawner) {
    // SAFETY: first thing on the main stack, before the scheduler starts.
    unsafe { stack::paint() };

    // Large enough to hold the pairing QR code, which is logged in one burst.
    rtt_target::rtt_init_log!(
        log::LevelFilter::Info,
        rtt_target::ChannelMode::NoBlockSkip,
        8192
    );
    info!("Memory test starting: the handshake beside Matter");

    esp_alloc::heap_allocator!(size: HEAP_SIZE - RECLAIMED_RAM);
    esp_alloc::heap_allocator!(#[ram(reclaimed)] size: RECLAIMED_RAM);

    let peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0);
    // The handshake runs at priority 0, below everything here.
    esp_rtos::CurrentThreadHandle::get().set_priority(1);
    worker::start();

    let stack = STACK.uninit().init_with(MatterStack::init(
        &TEST_DEV_DET,
        TEST_DEV_COMM,
        &TEST_DEV_ATT,
    ));

    // The true random source must stay alive while the crypto provider uses it.
    let _trng_source = esp_hal::rng::TrngSource::new(peripherals.RNG, peripherals.ADC1);
    let trng = esp_hal::rng::Trng::try_new().expect("random source is running");
    let crypto = default_crypto(
        reseeding_csprng(trng, 1000).expect("random generator starts"),
        DAC_PRIVKEY,
    );
    let mut weak_rand = crypto.weak_rand().expect("random generator starts");

    let on_off = on_off::OnOffHandler::new_standalone(
        Dataver::new_rand(&mut weak_rand),
        LIGHT_ENDPOINT_ID,
        VENDOR_KEYS_START + 0x10,
        LoggedLight,
    );

    let handler = EmptyHandler
        .chain(
            |e, _| e == ROOT_ENDPOINT_ID,
            Async(MatterStack::<0, EmbassyWifiNetwork>::root_handler(
                stack.matter(),
                &(),
                &mut weak_rand,
            )),
        )
        .chain(
            |e, c| e == LIGHT_ENDPOINT_ID && c == LoggedLight::CLUSTER.id,
            Async(on_off::HandlerAdaptor(&on_off)),
        )
        .chain(
            |e, c| e == LIGHT_ENDPOINT_ID && c == desc::DescHandler::CLUSTER.id,
            Async(desc::DescHandler::new(Dataver::new_rand(&mut weak_rand)).adapt()),
        );

    let mut flash = Flash::new(peripherals.FLASH, Default::default()).expect("flash opens");
    let mut store = open_store(&mut flash);
    stack
        .startup(&crypto, &mut store)
        .await
        .expect("saved Matter state loads");

    info!(
        "{}. Hold the button on GPIO0 for {RESET_SECS} s to forget all pairings",
        if stack.matter().has_fabrics() {
            "Already paired"
        } else {
            "Not paired yet"
        }
    );

    {
        let kv = stack.matter().kv(&mut store);

        // One Bluetooth stack, always on, for Matter pairing and the phones.
        let connector =
            BleConnector::new(peripherals.BT, Default::default()).expect("Bluetooth starts");
        let ble = trouble_host::new(
            ExternalController::<_, 20>::new(connector),
            BLE_RESOURCES.init_with(HostResources::new),
        )
        .build();
        let mut ble_runner = ble.runner();
        let mut bluetooth = pin!(async {
            loop {
                if ble_runner.run().await.is_err() {
                    panic!("the Bluetooth stack stopped");
                }
            }
        });

        // Matter advertises until it is paired, so the phones wait for that.
        let paired = async {
            while !stack.matter().has_fabrics() {
                Timer::after_secs(1).await;
            }
            info!("Phones can connect now");
        };
        let mut phones = pin!(async {
            phones::serve(ble.peripheral(), paired).await;
            Ok(())
        });

        let wifi = create_wifi_controller(peripherals.WIFI, ControllerConfig::default(), true)
            .expect("Wi-Fi starts");
        let mut matter = pin!(stack.run_wifi(
            EmbassyWifi::new(
                PreexistingWifiRadio::new(
                    EnetLegacyDriver::new(Interface::station()),
                    EspWifiController::new(wifi),
                    PreexistingGatt(TroubleBtpGattService::new(ble.peripheral(), BTP.take())),
                ),
                POOL.take(),
                weak_rand,
                false, // Unused: the Bluetooth stack is made above
                stack,
            ),
            &crypto,
            (NODE, &handler),
            &kv,
            (),
        ));

        // The lock's own button, wired between GPIO0 and GND.
        let button = Input::new(
            peripherals.GPIO0,
            InputConfig::default().with_pull(Pull::Up),
        );
        let mut reset = pin!(wait_for_reset_hold(button));
        let mut memory = pin!(log_free_memory());
        let mut practice = pin!(practice_handshakes());
        let mut delays = pin!(watch_for_delays());

        let radio = select3(&mut matter, &mut bluetooth, &mut phones).coalesce();
        let checks = select4(&mut reset, &mut memory, &mut practice, &mut delays).coalesce();
        select(radio, checks)
            .coalesce()
            .await
            .expect("Matter keeps running");
    }

    // Only the button hold ends the block above without an error.
    warn!("Forgetting all pairings");
    stack
        .reset(&crypto, (NODE, &handler), store)
        .await
        .expect("saved Matter state clears");
    warn!("Restarting");
    esp_hal::system::software_reset()
}

/// Opens Matter's storage in the flash partition set aside for settings (NVS).
///
/// The lock firmware doesn't use that partition.
fn open_store<'a>(flash: &'a mut Flash<'static, Blocking>) -> impl KvBlobStore + 'a {
    let mut buf = [0u8; PARTITION_TABLE_MAX_LEN];
    let table = read_partition_table(flash, &mut buf).expect("partition table reads");
    let nvs = table
        .find_partition(PartitionType::Data(DataPartitionSubType::Nvs))
        .expect("partition table is valid")
        .expect("partition table has an NVS partition");
    let len = nvs.len();
    info!("Matter state is stored at {:#x}, {len} bytes", nvs.offset());

    let region = nvs.as_flash_region(flash).expect("NVS partition opens");
    SeqMapKvBlobStore::new(BlockingAsync::new(region), 0..len)
}

/// Returns once the button has been held down for [`RESET_SECS`].
async fn wait_for_reset_hold(mut button: Input<'_>) -> Result<(), Error> {
    loop {
        button.wait_for_low().await;
        Timer::after_millis(50).await; // Debounce
        if button.is_high() {
            continue;
        }

        info!("Button down, keep holding for {RESET_SECS} s to forget all pairings");
        match select(button.wait_for_high(), Timer::after_secs(RESET_SECS)).await {
            Either::First(_) => {}
            Either::Second(_) => return Ok(()),
        }
    }
}

/// Runs the lock's share of a connection every few seconds, also while Matter is pairing.
async fn practice_handshakes() -> Result<(), Error> {
    let hello = include_bytes!("../../vectors/hello.bin");
    let ml_dsa = include_bytes!("../../vectors/phone_mldsa_signature.bin");
    let p256 = include_bytes!("../../vectors/phone_p256_signature.bin");
    let mut rounds = 0u32;
    loop {
        Timer::after_secs(PRACTICE_SECS).await;
        let replied = worker::run(Job::Hello(hello.to_vec())).await.is_some();
        let accepted = worker::run(Job::Prove([&ml_dsa[..], &p256[..]].concat()))
            .await
            .is_some();
        if !(replied && accepted) {
            error!("RESULT: FAIL, a handshake gave the wrong answer");
        }
        rounds += 1;
        if rounds.is_multiple_of(10) {
            info!("{rounds} practice handshakes done");
        }
    }
}

/// Records how late a 5 ms timer fires while a handshake is calculated. Never returns.
async fn watch_for_delays() -> Result<(), Error> {
    loop {
        let during = worker::WORKING.load(Ordering::Relaxed);
        let start = Instant::now();
        Timer::after_millis(5).await;
        if during {
            let late = start.elapsed().as_micros().saturating_sub(5_000) as u32;
            LONGEST_DELAY_US.fetch_max(late, Ordering::Relaxed);
        }
    }
}

/// Logs the lowest free memory since the start. Never returns.
async fn log_free_memory() -> Result<(), Error> {
    loop {
        Timer::after_secs(MEMORY_LOG_SECS).await;
        let heap = esp_alloc::HEAP.stats();
        let (stack_size, stack_unused) = stack::usage();
        let (slowest, worker_unused) = worker::usage();
        info!(
            "MEMORY: heap free {} of {} now, {} at the lowest; main stack never used {stack_unused} of {stack_size}; handshake stack never used {worker_unused} of {}; slowest step {slowest} us; longest delay {} us",
            heap.size - heap.current_usage,
            heap.size,
            heap.size - heap.max_usage,
            worker::STACK_SIZE,
            LONGEST_DELAY_US.load(Ordering::Relaxed)
        );
    }
}
