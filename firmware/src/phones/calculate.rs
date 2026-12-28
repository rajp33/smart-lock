//! The thread for the slow calculations, below everything else in priority.
//!
//! It has a stack of its own, so the button, the servo and Matter keep running
//! while it works. This is the one place where functions may use more than
//! 1,024 bytes of stack.

use core::sync::atomic::{AtomicU32, Ordering};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::mutex::Mutex;
use embassy_time::Instant;
use esp_rtos::embassy::Executor;
use esp_rtos::thread::{Stack, ThreadSpawner};
use smart_lock_core::access::session::{Done, Job};
use static_cell::{ConstStaticCell, StaticCell};

use crate::random::ChipRng;
use crate::stack_usage;

/// The largest calculation, checking an ML-DSA signature, needs 46 to 54 KB.
/// It depends on how the compiler arranges it.
pub const STACK_SIZE: usize = 60 * 1024;

static STACK: ConstStaticCell<Stack<STACK_SIZE>> = ConstStaticCell::new(Stack::new());
static EXECUTOR: StaticCell<Executor> = StaticCell::new();
static JOBS: Channel<CriticalSectionRawMutex, (u32, Job), 1> = Channel::new();
static RESULTS: Channel<CriticalSectionRawMutex, (u32, Done), 1> = Channel::new();
/// Held by the connection whose job is running. Counts the jobs.
static TURN: Mutex<CriticalSectionRawMutex, u32> = Mutex::new(0);

static SLOWEST_US: AtomicU32 = AtomicU32::new(0);
static UNUSED_STACK: AtomicU32 = AtomicU32::new(STACK_SIZE as u32);

/// Start the thread, and put the calling thread above it.
///
/// Call this once, from the main thread.
pub fn start() {
    esp_rtos::CurrentThreadHandle::get().set_priority(1);
    let stack = STACK.take();
    let bottom = &raw const *stack as usize;
    ThreadSpawner::from_static(stack)
        .with_name("calculate")
        .with_priority(0)
        .spawn(move || {
            // SAFETY: this is the thread's own stack, and it has only just started.
            unsafe { stack_usage::paint_thread(bottom) };
            EXECUTOR
                .init(Executor::new())
                .run(|spawner| spawner.spawn(serve(bottom).expect("the task starts once")))
        });
}

/// Run one job. Others wait for their turn.
pub async fn run(job: Job) -> Done {
    let mut turn = TURN.lock().await;
    *turn = turn.wrapping_add(1);
    let number = *turn;
    JOBS.send((number, job)).await;
    loop {
        // An earlier phone may have left while its job ran.
        let (finished, done) = RESULTS.receive().await;
        if finished == number {
            return done;
        }
    }
}

/// The slowest job so far in microseconds, and the stack never used.
pub fn usage() -> (u32, u32) {
    (
        SLOWEST_US.load(Ordering::Relaxed),
        UNUSED_STACK.load(Ordering::Relaxed),
    )
}

#[allow(
    clippy::large_stack_frames,
    reason = "the calculations have a stack of their own"
)]
#[embassy_executor::task]
async fn serve(bottom: usize) {
    loop {
        let (number, job) = JOBS.receive().await;
        let start = Instant::now();
        let done = job.run::<ChipRng>();
        SLOWEST_US.fetch_max(start.elapsed().as_micros() as u32, Ordering::Relaxed);
        let unused = stack_usage::thread_never_used(bottom, STACK_SIZE);
        UNUSED_STACK.store(unused as u32, Ordering::Relaxed);
        RESULTS.send((number, done)).await;
    }
}
