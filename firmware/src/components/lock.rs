//! The lock: takes requests from every source and moves the servo.
//!
//! The rules live in [`smart_lock_core::LockController`]. This module gives it
//! the time, the switch positions and the requests, and drives the servo when
//! it says so. Nothing else in the firmware can reach the servo.

use core::cell::{Cell, RefCell};

use defmt::{info, warn};
use embassy_futures::select::select;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
#[cfg(feature = "matter")]
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};
use smart_lock_core::{
    Accepted, Action, DenyReason, Enrollment, HISTORY_LEN, LockController, LockEvent, LockStatus,
    Position, PositionFilter, Record, Request, Requester, Sensing, SwitchFault, SwitchReading,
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

/// Wakes the lock task for a new movement. It carries no movement itself, so a
/// late wake-up can't restart one that has already ended.
static WAKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();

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
                Accepted::Move(_) => WAKE.signal(()),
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
    if smart_lock_core::controller::needs_state_report(&result) {
        STATUS_CHANGED.signal(());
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
    let mut driving: Option<Action> = None;
    let mut known_fault: Option<SwitchFault> = None;

    loop {
        if BENCH_BUILD && Instant::now() >= next_bench_warning {
            warn!("BENCH BUILD: the lock position is assumed, not measured. Not for a door.");
            next_bench_warning = Instant::now() + BENCH_WARNING_INTERVAL;
        }

        select(WAKE.wait(), Timer::after(POLL_INTERVAL)).await;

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
        let steady = reading.map(|reading| filter.update(reading, now_ms));
        let (event, target) = CONTROLLER.lock(|cell| {
            let mut controller = cell.borrow_mut();
            controller.add_unwatched_time(unwatched.as_millis());
            let event = steady
                .and_then(|position| controller.position_changed(position, now_ms))
                .or_else(|| controller.tick(now_ms));
            (event, controller.moving_to())
        });

        // The servo follows the controller, so it stops whenever a movement ends.
        if target != driving {
            driving = target;
            if let Some(servo) = servo.as_mut() {
                match target {
                    Some(action) => servo.drive(action),
                    None => servo.release(),
                }
            }
        }

        // A fault ends only with a steady position, so a loose wire doesn't fill the log.
        let fault = match steady {
            Some(Position::Unknown) => reading.and_then(SwitchReading::fault).or(known_fault),
            Some(Position::Locked | Position::Unlocked | Position::Between) | None => None,
        };
        if fault != known_fault {
            match fault {
                Some(fault) => warn!("Position switches: {}. The position is unknown.", fault),
                None => info!("Position switches: working again"),
            }
            known_fault = fault;
        }

        if let Some(event) = event {
            report(event);
        }
        match event {
            Some(LockEvent::Operated { action, cause }) => {
                info!("Lock: {} done, cause {}", action, cause);
            }
            Some(LockEvent::Jammed { action, requester }) => {
                warn!("Lock: JAMMED on {}, asked by {}", action, requester);
            }
            Some(LockEvent::Denied { .. }) | None => {}
        }
        publish(registry);
    }
}
