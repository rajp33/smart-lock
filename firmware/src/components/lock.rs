//! The lock: takes requests from every source and moves the servo.
//!
//! The rules live in [`smart_lock_core::LockController`]. This module gives it
//! the time, the switch positions and the requests, and drives the servo when
//! it says so. Nothing else in the firmware can reach the servo.

use core::cell::RefCell;

use defmt::{info, warn};
use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};
use smart_lock_core::{
    Accepted, Action, DenyReason, Enrollment, LockController, LockEvent, LockStatus,
    PositionFilter, Request, Requester, Sensing,
};

use super::ComponentRegistry;
use super::led::{StatusIndication, show_status_with_fallback};
use super::position::PositionSwitches;
use super::servo::ServoHandle;

const POLL_INTERVAL: Duration = Duration::from_millis(20);
const BENCH_WARNING_INTERVAL: Duration = Duration::from_secs(60);

/// Whether this build assumes positions instead of reading the switches.
pub const BENCH_BUILD: bool = cfg!(feature = "bench-assumed-position");

const SENSING: Sensing = if BENCH_BUILD {
    Sensing::Assumed
} else {
    Sensing::Switches
};

static CONTROLLER: Mutex<CriticalSectionRawMutex, RefCell<LockController>> =
    Mutex::new(RefCell::new(LockController::new(SENSING, true)));

/// An allowed movement on its way to the lock task. The controller refuses
/// requests while the lock moves, so one slot is enough.
static MOVE: Signal<CriticalSectionRawMutex, Action> = Signal::new();

/// No phone or home can be enrolled in this build.
struct NobodyEnrolled;

impl Enrollment for NobodyEnrolled {
    fn is_enrolled(&self, _requester: Requester) -> bool {
        false
    }
}

/// Ask to lock or unlock. This is the only way to move the lock.
///
/// Returns before the movement finishes.
pub fn request(
    registry: &ComponentRegistry,
    requester: Requester,
    action: Action,
) -> Result<Accepted, DenyReason> {
    let now_ms = Instant::now().as_millis();
    let request = Request {
        requester,
        action,
        started_ms: now_ms,
    };
    let result = CONTROLLER.lock(|cell| {
        cell.borrow_mut()
            .request(request, now_ms, &NobodyEnrolled)
            .inspect(|accepted| match accepted {
                Accepted::Move(action) => MOVE.signal(*action),
                Accepted::AlreadyThere => {}
            })
    });
    match result {
        Ok(accepted) => info!("Lock: {} asked by {}: {}", action, requester, accepted),
        Err(reason) => warn!("Lock: {} refused for {}: {}", action, requester, reason),
    }
    publish(registry);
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
    let state = CONTROLLER.lock(|cell| cell.borrow().lock_state());
    if registry.update_lock_state(state) {
        show_current_status(registry);
    }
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
        let now_ms = Instant::now().as_millis();
        let event = CONTROLLER.lock(|cell| {
            let mut controller = cell.borrow_mut();
            reading
                .and_then(|reading| {
                    controller.position_changed(filter.update(reading, now_ms), now_ms)
                })
                .or_else(|| controller.tick(now_ms))
        });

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
