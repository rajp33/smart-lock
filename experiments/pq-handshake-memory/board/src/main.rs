//! Measures whether the quantum-safe handshake fits in the ESP32-C6's memory while Wi-Fi
//! and Bluetooth are running, and how long the lock's share takes.
//!
//! Test firmware only. It drives no output pins, stores nothing and accepts no connections.
#![no_std]
#![no_main]

extern crate alloc;

use core::alloc::{GlobalAlloc, Layout};
use core::hint::black_box;
use core::sync::atomic::{AtomicUsize, Ordering};

use defmt::{error, info, warn};
use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_futures::select::select;
use embassy_time::{Duration, Instant, Timer};
use esp_hal::clock::CpuClock;
use esp_hal::timer::timg::TimerGroup;
use esp_radio::ble::controller::BleConnector;
use esp_radio::wifi::WifiController;
use esp_radio::wifi::scan::ScanConfig;
use pq_handshake::{LockKeys, Refused, check_ml_dsa, check_p256, lock_handshake};
use static_cell::StaticCell;
use trouble_host::prelude::*;

esp_bootloader_esp_idf::esp_app_desc!();

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    error!(
        "RESULT: FAIL, stopped by a panic: {}",
        defmt::Display2Format(info)
    );
    loop {}
}

/// Rounds to run with both radios on.
const ROUNDS: u32 = 20;
/// How far below the current stack pointer to look for stack use.
const STACK_WINDOW: usize = 160 * 1024;
/// Kept clear at the bottom of the stack, where esp-hal places its guard word.
const STACK_MARGIN: usize = 256;
const PAINT: u32 = 0xA5A5_5A5A;

type BleController = ExternalController<BleConnector<'static>, 20>;
type BleResources = HostResources<BleController, DefaultPacketPool, 3, 2, 1, 0>;

static BLE_RESOURCES: StaticCell<BleResources> = StaticCell::new();

/// Counts the heap that Rust code uses, on top of the allocator the product uses. The
/// radio driver's own C allocations are only in the totals.
struct CountingHeap;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { GlobalAlloc::alloc(&esp_alloc::HEAP, layout) };
        if !pointer.is_null() {
            let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(live, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { GlobalAlloc::dealloc(&esp_alloc::HEAP, pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingHeap = CountingHeap;

/// The chip's random generator, in the form the handshake library expects.
#[derive(Clone, Default)]
struct ChipRng;

impl rand_core::RngCore for ChipRng {
    fn next_u32(&mut self) -> u32 {
        esp_hal::rng::Rng::new().random()
    }
    fn next_u64(&mut self) -> u64 {
        (u64::from(self.next_u32()) << 32) | u64::from(self.next_u32())
    }
    fn fill_bytes(&mut self, bytes: &mut [u8]) {
        esp_hal::rng::Rng::new().read(bytes);
    }
    fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), rand_core::Error> {
        self.fill_bytes(bytes);
        Ok(())
    }
}
// Truly random only while a radio is on. That is enough for a measurement.
impl rand_core::CryptoRng for ChipRng {}

fn stack_limits() -> (usize, usize) {
    unsafe extern "C" {
        static _stack_end_cpu0: u32;
        static _stack_start_cpu0: u32;
    }
    (
        &raw const _stack_end_cpu0 as usize,
        &raw const _stack_start_cpu0 as usize,
    )
}

#[inline(always)]
fn stack_pointer() -> usize {
    let pointer: usize;
    unsafe { core::arch::asm!("mv {}, sp", out(reg) pointer, options(nomem, nostack)) };
    pointer
}

/// One measured step.
#[derive(Clone, Copy, Default)]
struct Cost {
    micros: u64,
    stack: usize,
    heap: usize,
}

impl Cost {
    fn max(self, other: Self) -> Self {
        Self {
            micros: self.micros.max(other.micros),
            stack: self.stack.max(other.stack),
            heap: self.heap.max(other.heap),
        }
    }
}

/// Run `work` and measure its time, stack and heap. Interrupts that land in between are
/// included, as they would be in the product.
#[inline(never)]
fn measure(work: impl FnOnce() -> bool) -> (bool, Cost) {
    let pointer = stack_pointer();
    let bottom = (stack_limits().0 + STACK_MARGIN).max(pointer.saturating_sub(STACK_WINDOW));
    let top = pointer - 256;
    let mut address = bottom.next_multiple_of(4);
    let first = address;
    // The words between `bottom` and `top` are below every live stack frame. An interrupt
    // may use them while painting, so interrupts are held off for that short time.
    critical_section::with(|_| {
        while address < top {
            unsafe { (address as *mut u32).write_volatile(PAINT) };
            address += 4;
        }
    });

    let live = LIVE.load(Ordering::Relaxed);
    PEAK.store(live, Ordering::Relaxed);
    let start = Instant::now();
    let passed = work();
    let micros = start.elapsed().as_micros();
    let heap = PEAK.load(Ordering::Relaxed).saturating_sub(live);

    let mut lowest = first;
    while lowest < top && unsafe { (lowest as *const u32).read_volatile() } == PAINT {
        lowest += 4;
    }
    (
        passed,
        Cost {
            micros,
            stack: pointer - lowest,
            heap,
        },
    )
}

struct Vectors {
    keys: LockKeys,
}

const PHONE_SECRET: [u8; 32] = [9; 32];
static HELLO: &[u8] = include_bytes!("../../vectors/hello.bin");
static TEXT: &[u8] = include_bytes!("../../vectors/signed_text.bin");
static ML_DSA_KEY: &[u8] = include_bytes!("../../vectors/phone_mldsa_public.bin");
static ML_DSA_SIGNATURE: &[u8] = include_bytes!("../../vectors/phone_mldsa_signature.bin");
static P256_KEY: &[u8] = include_bytes!("../../vectors/phone_p256_public.bin");
static P256_SIGNATURE: &[u8] = include_bytes!("../../vectors/phone_p256_signature.bin");

impl Vectors {
    fn load() -> Self {
        Self {
            keys: LockKeys::from_bytes(
                include_bytes!("../../vectors/lock_x25519_public.bin"),
                include_bytes!("../../vectors/lock_x25519_secret.bin"),
                include_bytes!("../../vectors/lock_mlkem_public.bin"),
                include_bytes!("../../vectors/lock_mlkem_secret.bin"),
            ),
        }
    }

    /// The lock's work for one connection. Returns the cost of each step.
    fn connection(&self) -> (bool, [Cost; 3]) {
        let (handshake_ok, handshake) = measure(|| {
            let result = lock_handshake::<ChipRng>(&self.keys, &PHONE_SECRET, black_box(HELLO));
            matches!(result, Ok((id, _, _)) if &id == b"PHONEID8")
        });
        let (ml_dsa_ok, ml_dsa) =
            measure(|| check_ml_dsa(ML_DSA_KEY, TEXT, black_box(ML_DSA_SIGNATURE)).is_ok());
        let (p256_ok, p256) =
            measure(|| check_p256(P256_KEY, TEXT, black_box(P256_SIGNATURE)).is_ok());
        (
            handshake_ok && ml_dsa_ok && p256_ok,
            [handshake, ml_dsa, p256],
        )
    }

    /// Damaged input must be refused on the chip too.
    fn refuses_damaged_input(&self) -> bool {
        let mut hello = HELLO.to_vec();
        hello[100] ^= 1;
        let hello_refused = matches!(
            lock_handshake::<ChipRng>(&self.keys, &PHONE_SECRET, &hello),
            Err(Refused::Hello)
        );
        drop(hello);
        let mut signature = ML_DSA_SIGNATURE.to_vec();
        signature[100] ^= 1;
        let ml_dsa_refused = check_ml_dsa(ML_DSA_KEY, TEXT, &signature) == Err(Refused::MlDsa);
        let mut signature = P256_SIGNATURE.to_vec();
        signature[10] ^= 1;
        let p256_refused = check_p256(P256_KEY, TEXT, &signature) == Err(Refused::P256);
        hello_refused && ml_dsa_refused && p256_refused
    }
}

fn report(label: &str, costs: &[Cost; 3]) {
    for (name, cost) in ["handshake", "ML-DSA check", "P-256 check"]
        .iter()
        .zip(costs)
    {
        if cost.stack + 8 >= STACK_WINDOW {
            warn!(
                "{} filled the whole stack window, so its figure is a minimum",
                name
            );
        }
        info!(
            "{}: {}: {} us, stack {} bytes, heap {} bytes",
            label, name, cost.micros, cost.stack, cost.heap
        );
    }
}

fn heap_line(label: &str) {
    let stats = esp_alloc::HEAP.stats();
    info!(
        "{}: heap {} bytes, in use {}, free {}, most ever used {}",
        label,
        stats.size,
        stats.current_usage,
        stats.size - stats.current_usage,
        stats.max_usage
    );
}

/// Keep Bluetooth advertising as a load. Nobody can do anything if they connect.
async fn advertise(connector: BleConnector<'static>) {
    let controller: BleController = ExternalController::new(connector);
    let resources = BLE_RESOURCES.init(HostResources::new());
    let stack = trouble_host::new(controller, resources)
        .set_random_address(Address::random([0xff, 0x8f, 0x1a, 0x05, 0xe4, 0xff]))
        .build();
    let mut runner = stack.runner();
    let mut peripheral = stack.peripheral();

    let mut data = [0; 31];
    let length = AdStructure::encode_slice(
        &[
            AdStructure::Flags(LE_GENERAL_DISCOVERABLE | BR_EDR_NOT_SUPPORTED),
            AdStructure::CompleteLocalName(b"PQ memory test"),
        ],
        &mut data,
    )
    .unwrap();

    let advertising = async {
        loop {
            let started = peripheral
                .advertise(
                    &Default::default(),
                    Advertisement::ConnectableScannableUndirected {
                        adv_data: &data[..length],
                        scan_data: &[],
                    },
                )
                .await;
            match started {
                Ok(advertiser) => drop(advertiser.accept().await),
                Err(_) => {
                    error!("RESULT: FAIL, Bluetooth could not advertise");
                    core::future::pending::<()>().await;
                }
            }
        }
    };
    if select(runner.run(), advertising).await.is_first() {
        error!("RESULT: FAIL, the Bluetooth stack stopped");
    }
}

/// Run the handshake while Wi-Fi scans and Bluetooth advertises, then print the result.
async fn rounds(vectors: &Vectors, wifi: &mut WifiController<'_>) {
    let mut worst = [Cost::default(); 3];
    let mut slowest = 0;
    let mut passed = true;
    let scan = ScanConfig::default().with_max(10);
    for round in 1..=ROUNDS {
        info!("round {} of {} starts", round, ROUNDS);
        let work = async {
            // Let the scan get going first.
            Timer::after(Duration::from_millis(200)).await;
            vectors.connection()
        };
        let (scanned, (ok, costs)) = join(wifi.scan_async(&scan), work).await;
        if scanned.is_err() {
            warn!("the Wi-Fi scan failed in round {}", round);
            passed = false;
        }
        passed &= ok;
        slowest = slowest.max(costs.iter().map(|cost| cost.micros).sum());
        for (worst, cost) in worst.iter_mut().zip(costs) {
            *worst = worst.max(cost);
        }
    }
    passed &= vectors.refuses_damaged_input();

    report("worst, radios on", &worst);
    heap_line("end");
    let (bottom, top) = stack_limits();
    let stack_free =
        (stack_pointer() - bottom).saturating_sub(worst.iter().map(|c| c.stack).max().unwrap_or(0));
    info!(
        "main stack {} bytes, free at the deepest point {}",
        top - bottom,
        stack_free
    );
    if passed {
        info!(
            "RESULT: PASS, {} rounds, slowest connection {} us",
            ROUNDS, slowest
        );
    } else {
        error!("RESULT: FAIL, a check gave the wrong answer or a scan failed");
    }
}

#[esp_rtos::main]
async fn main(_spawner: Spawner) -> ! {
    rtt_target::rtt_init_defmt!();
    let peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));

    // The same heap as the product firmware.
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 65536);
    esp_alloc::heap_allocator!(size: 64 * 1024);

    esp_rtos::start(TimerGroup::new(peripherals.TIMG0).timer0);
    Timer::after(Duration::from_millis(100)).await;

    info!("Memory test for the quantum-safe handshake. No pins are driven.");
    heap_line("start");
    let vectors = Vectors::load();
    let (ok, costs) = vectors.connection();
    report("radios off", &costs);
    if !ok {
        error!("RESULT: FAIL, a check gave the wrong answer with the radios off");
    }

    let mut wifi =
        WifiController::new(peripherals.WIFI, Default::default()).expect("Wi-Fi did not start");
    heap_line("Wi-Fi on");
    let connector =
        BleConnector::new(peripherals.BT, Default::default()).expect("Bluetooth did not start");
    heap_line("Wi-Fi and Bluetooth on");

    join(advertise(connector), rounds(&vectors, &mut wifi)).await;
    loop {
        Timer::after(Duration::from_secs(60)).await;
    }
}
