//! The lock: takes requests from every source and moves the servo.
//!
//! The rules live in [`smart_lock_core::LockController`]. This module gives it
//! the time, the switch positions and the requests, and drives the servo when
//! it says so. Nothing else in the firmware can reach the servo.

use core::cell::{Cell, RefCell};

use defmt::{info, warn};
use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
#[cfg(feature = "matter")]
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};
use smart_lock_core::{
    Accepted, Action, DenyReason, Enrollment, HISTORY_LEN, LockController, LockEvent, LockStatus,
    PositionFilter, Record, Request, Requester, Sensing,
};

use super::ComponentRegistry;
use super::led::{StatusIndication, show_status_with_fallback};
use super::position::PositionSwitches;
use super::servo::ServoHandle;

const POLL_INTERVAL: Duration = Duration::from_millis(20);
/// A longer gap between two looks at the switches means the lock was held up.
const LONGEST_NORMAL_GAP: Duration = Duration::from_millis(100);
const BENCH_WARNING_INTERVAL: Duration = Duration::from_secs(60);

/// Whether this build assumes positions instead of reading the switches.
pub const BENCH_BUILD: bool = cfg!(feature = "bench-assumed-position");

const SENSING: Sensing = if BENCH_BUILD {
    Sensing::Assumed
} else {
    Sensing::Switches
};

static CONTROLLER: Mutex<CriticalSectionRawMutex, RefCell<LockController>> =
    Mutex::new(RefCell::new(LockController::new(SENSING)));

/// The status and jam flag last shown, to notice a change.
static SHOWN: Mutex<CriticalSectionRawMutex, Cell<(LockStatus, bool)>> =
    Mutex::new(Cell::new((LockStatus::Unknown, false)));

/// Events for Matter to report.
#[cfg(feature = "matter")]
pub static EVENTS: Channel<CriticalSectionRawMutex, LockEvent, 8> = Channel::new();

/// Fired when Matter should report [`status`]: when it changes, and when a
/// request ends without a movement.
#[cfg(feature = "matter")]
pub static STATUS_CHANGED: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// An allowed movement on its way to the lock task. The controller refuses
/// requests while the lock moves, so one slot is enough.
static MOVE: Signal<CriticalSectionRawMutex, Action> = Signal::new();

/// For the button, which has nobody to enroll.
pub struct NobodyEnrolled;

impl Enrollment for NobodyEnrolled {
    fn is_enrolled(&self, _requester: Requester) -> bool {
        false
    }
}

/// Ask to lock or unlock, starting now. See [`submit`].
pub fn request(
    registry: &ComponentRegistry,
    requester: Requester,
    action: Action,
    enrollment: &impl Enrollment,
) -> Result<Accepted, DenyReason> {
    let request = Request {
        requester,
        action,
        started_ms: Instant::now().as_millis(),
    };
    submit(registry, request, enrollment)
}

/// Ask to lock or unlock. This is the only way to move the lock.
///
/// Returns before the movement finishes. `enrollment` is asked, at the moment
/// of the decision, whether the requester may still use the lock.
pub fn submit(
    registry: &ComponentRegistry,
    request: Request,
    enrollment: &impl Enrollment,
) -> Result<Accepted, DenyReason> {
    let now_ms = Instant::now().as_millis();
    let Request {
        requester, action, ..
    } = request;
    let result = CONTROLLER.lock(|cell| {
        cell.borrow_mut()
            .request(request, now_ms, enrollment)
            .inspect(|accepted| match accepted {
                Accepted::Move(action) => MOVE.signal(*action),
                Accepted::AlreadyThere | Accepted::AlreadyMoving => {}
            })
    });
    match result {
        Ok(accepted) => info!("Lock: {} asked by {}: {}", action, requester, accepted),
        Err(reason) => {
            warn!("Lock: {} refused for {}: {}", action, requester, reason);
            report(LockEvent::Denied {
                action,
                requester,
                reason,
            });
        }
    }
    publish(registry);
    // A home app shows "Locking" from the tap until it hears the state. Without a
    // movement nothing changes, so the unchanged state has to be reported.
    #[cfg(feature = "matter")]
    match result {
        Ok(Accepted::Move(_) | Accepted::AlreadyMoving) => {}
        Ok(Accepted::AlreadyThere) | Err(_) => STATUS_CHANGED.signal(()),
    }
    result
}

/// What a short press of the inside button should ask for.
pub fn button_action() -> Action {
    CONTROLLER.lock(|cell| cell.borrow().button_action())
}

/// Show the lock's current state on the LED.
pub fn show_current_status(registry: &ComponentRegistry) {
    let (status, jammed) = CONTROLLER.lock(|cell| {
        let controller = cell.borrow();
        (controller.status(), controller.is_jammed())
    });
    let indication = match status {
        _ if jammed => StatusIndication::Error,
        LockStatus::Locked => StatusIndication::Locked,
        LockStatus::Unlocked => StatusIndication::Unlocked,
        LockStatus::NotFullyLocked => StatusIndication::Processing,
        LockStatus::Unknown => StatusIndication::Idle,
    };
    show_status_with_fallback(registry, indication);
}

/// Copy the controller's state to the registry, and to the LED if it changed.
fn publish(registry: &ComponentRegistry) {
    let (state, shown) = CONTROLLER.lock(|cell| {
        let controller = cell.borrow();
        (
            controller.lock_state(),
            (controller.status(), controller.is_jammed()),
        )
    });
    registry.update_lock_state(state);
    if SHOWN.lock(|cell| cell.replace(shown)) != shown {
        show_current_status(registry);
        #[cfg(feature = "matter")]
        STATUS_CHANGED.signal(());
    }
}

/// Pass an event on to Matter, if this build has it.
fn report(event: LockEvent) {
    #[cfg(feature = "matter")]
    if EVENTS.try_send(event).is_err() {
        warn!("Lock: too many events, {} not reported to Matter", event);
    }
    #[cfg(not(feature = "matter"))]
    let _ = event;
}

/// The state to report to home apps.
pub fn status() -> LockStatus {
    CONTROLLER.lock(|cell| cell.borrow().status())
}

/// The state to show on phones, and whether the last movement failed.
pub fn status_and_jam() -> (LockStatus, bool) {
    CONTROLLER.lock(|cell| {
        let controller = cell.borrow();
        (controller.status(), controller.is_jammed())
    })
}

/// What happened lately, oldest first.
pub fn history() -> [Option<Record>; HISTORY_LEN] {
    CONTROLLER.lock(|cell| {
        let controller = cell.borrow();
        let mut records = controller.history().copied();
        core::array::from_fn(|_| records.next())
    })
}

/// Whether a movement is in progress.
pub fn is_moving() -> bool {
    CONTROLLER.lock(|cell| cell.borrow().is_moving())
}

/// Whether home apps may lock and unlock.
pub fn remote_allowed() -> bool {
    CONTROLLER.lock(|cell| cell.borrow().remote_allowed())
}

/// Allow or refuse lock and unlock from home apps.
pub fn set_remote_allowed(allowed: bool) {
    CONTROLLER.lock(|cell| cell.borrow_mut().set_remote_allowed(allowed));
}

/// Refuse every request from now until the restart that ends a reset.
pub fn begin_reset() {
    CONTROLLER.lock(|cell| cell.borrow_mut().begin_reset());
}

/// Embassy task that owns the servo and the position switches.
///
/// It never moves the servo by itself, including at start-up.
#[embassy_executor::task]
pub async fn lock_task(
    registry: &'static ComponentRegistry,
    mut servo: Option<ServoHandle<'static>>,
    mut switches: PositionSwitches,
) {
    if servo.is_some() {
        CONTROLLER.lock(|cell| cell.borrow_mut().set_servo_ready());
    }
    let mut filter = PositionFilter::new();
    let mut next_bench_warning = Instant::now();
    let mut last_look = Instant::now();

    loop {
        if BENCH_BUILD && Instant::now() >= next_bench_warning {
            warn!("BENCH BUILD: the lock position is assumed, not measured. Not for a door.");
            next_bench_warning = Instant::now() + BENCH_WARNING_INTERVAL;
        }

        if let Either::First(action) = select(MOVE.wait(), Timer::after(POLL_INTERVAL)).await
            && let Some(servo) = servo.as_mut()
        {
            servo.drive(action);
        }

        let reading = if BENCH_BUILD {
            None
        } else {
            Some(switches.read().await)
        };
        let now = Instant::now();
        let now_ms = now.as_millis();
        // Matter's calculations can hold the processor for a while.
        let unwatched = (now - last_look)
            .checked_sub(LONGEST_NORMAL_GAP)
            .unwrap_or(Duration::MIN);
        last_look = now;
        let event = CONTROLLER.lock(|cell| {
            let mut controller = cell.borrow_mut();
            controller.add_unwatched_time(unwatched.as_millis());
            reading
                .and_then(|reading| {
                    controller.position_changed(filter.update(reading, now_ms), now_ms)
                })
                .or_else(|| controller.tick(now_ms))
        });

        if let Some(event) = event {
            report(event);
        }
        match event {
            Some(LockEvent::Operated { action, cause }) => {
                info!("Lock: {} done, cause {}", action, cause);
                release(&mut servo);
            }
            Some(LockEvent::Jammed { action, requester }) => {
                warn!("Lock: JAMMED on {}, asked by {}", action, requester);
                release(&mut servo);
            }
            Some(LockEvent::Denied { .. }) | None => {}
        }
        publish(registry);
    }
}

fn release(servo: &mut Option<ServoHandle<'static>>) {
    if let Some(servo) = servo {
        servo.release();
    }
}
