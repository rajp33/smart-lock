//! The thread that runs the slow calculations, below everything else in priority.
//!
//! It has a stack of its own, so the rest of the firmware keeps running while it works.

extern crate alloc;

use alloc::vec::Vec;

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::mutex::Mutex;
use embassy_time::Instant;
use esp_rtos::embassy::Executor;
use esp_rtos::thread::{Stack, ThreadSpawner};
use pq_handshake::{LockKeys, check_ml_dsa, check_p256, lock_handshake};
use static_cell::{ConstStaticCell, StaticCell};

/// Stack for the calculations. The largest step needs about 44 KB.
pub const STACK_SIZE: usize = 52 * 1024;

/// Value written to the unused stack.
const PAINT: u32 = 0xC5C5_C5C5;

/// Left alone just below the current frame while painting.
const FRAME_MARGIN: usize = 512;

/// The public test secret that the vectors were made with.
const PHONE_SECRET: [u8; 32] = [9; 32];

static STACK: ConstStaticCell<Stack<STACK_SIZE>> = ConstStaticCell::new(Stack::new());
static EXECUTOR: StaticCell<Executor> = StaticCell::new();
static JOBS: Channel<CriticalSectionRawMutex, (u32, Job), 1> = Channel::new();
static RESULTS: Channel<CriticalSectionRawMutex, (u32, Outcome), 1> = Channel::new();
/// Held by the caller whose job is running. Counts the jobs.
static TURN: Mutex<CriticalSectionRawMutex, u32> = Mutex::new(0);

/// A calculation is running.
pub static WORKING: AtomicBool = AtomicBool::new(false);
static SLOWEST_US: AtomicU32 = AtomicU32::new(0);
static LOWEST_FREE_STACK: AtomicU32 = AtomicU32::new(u32::MAX);

/// One step of a connection.
pub enum Job {
    /// Read a hello and make the reply.
    Hello(Vec<u8>),
    /// Check an ML-DSA-65 signature followed by a P-256 signature.
    Prove(Vec<u8>),
}

/// The answer to a [`Job`], or `None` if it was refused.
pub type Outcome = Option<Vec<u8>>;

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
// Truly random while a radio is on, which is good enough for a measurement.
impl rand_core::CryptoRng for ChipRng {}

/// Start the thread. The main task must run at a higher priority than 0.
pub fn start() {
    let stack = STACK.take();
    let bottom = &raw const *stack as usize;
    ThreadSpawner::from_static(stack)
        .with_name("handshake")
        .with_priority(0)
        .spawn(move || {
            // SAFETY: this thread owns the stack, and nothing below the margin is in use yet.
            unsafe { paint(bottom) };
            EXECUTOR
                .init(Executor::new())
                .run(|spawner| spawner.spawn(serve(bottom).expect("the task starts once")))
        });
}

/// Run one job. Others wait for their turn.
pub async fn run(job: Job) -> Outcome {
    let mut turn = TURN.lock().await;
    *turn = turn.wrapping_add(1);
    let number = *turn;
    JOBS.send((number, job)).await;
    loop {
        // An earlier caller may have been dropped while waiting, and left its answer behind.
        let (answered, outcome) = RESULTS.receive().await;
        if answered == number {
            return outcome;
        }
    }
}

/// The slowest step so far in microseconds, and the stack never used.
pub fn usage() -> (u32, u32) {
    (
        SLOWEST_US.load(Ordering::Relaxed),
        LOWEST_FREE_STACK.load(Ordering::Relaxed),
    )
}

#[embassy_executor::task]
async fn serve(bottom: usize) {
    let keys = LockKeys::from_bytes(
        include_bytes!("../../vectors/lock_x25519_public.bin"),
        include_bytes!("../../vectors/lock_x25519_secret.bin"),
        include_bytes!("../../vectors/lock_mlkem_public.bin"),
        include_bytes!("../../vectors/lock_mlkem_secret.bin"),
    );
    loop {
        let (number, job) = JOBS.receive().await;
        WORKING.store(true, Ordering::Relaxed);
        let start = Instant::now();
        let outcome = calculate(&keys, &job);
        let micros = start.elapsed().as_micros() as u32;
        SLOWEST_US.fetch_max(micros, Ordering::Relaxed);
        LOWEST_FREE_STACK.store(never_used(bottom), Ordering::Relaxed);
        WORKING.store(false, Ordering::Relaxed);
        RESULTS.send((number, outcome)).await;
    }
}

#[inline(never)]
fn calculate(keys: &LockKeys, job: &Job) -> Outcome {
    match job {
        Job::Hello(hello) => lock_handshake::<ChipRng>(keys, &PHONE_SECRET, hello)
            .ok()
            .map(|(_, reply, _)| reply),
        Job::Prove(signatures) => {
            let text = include_bytes!("../../vectors/signed_text.bin");
            let (ml_dsa, p256) = signatures.split_at_checked(3309)?;
            check_ml_dsa(
                include_bytes!("../../vectors/phone_mldsa_public.bin"),
                text,
                ml_dsa,
            )
            .ok()?;
            check_p256(
                include_bytes!("../../vectors/phone_p256_public.bin"),
                text,
                p256.get(..64)?,
            )
            .ok()?;
            Some(Vec::new())
        }
    }
}

/// Lowest painted address, above the scheduler's guard word.
fn first_word(bottom: usize) -> usize {
    bottom + 256
}

#[inline(never)]
unsafe fn paint(bottom: usize) {
    let marker = 0u32;
    let top = (&raw const marker as usize - FRAME_MARGIN) & !3;
    let mut word = first_word(bottom);
    while word < top {
        unsafe { (word as *mut u32).write_volatile(PAINT) };
        word += 4;
    }
}

fn never_used(bottom: usize) -> u32 {
    let mut word = first_word(bottom);
    // Reads stay inside this thread's own stack.
    while word < bottom + STACK_SIZE && unsafe { (word as *const u32).read_volatile() } == PAINT {
        word += 4;
    }
    (word - bottom) as u32
}
