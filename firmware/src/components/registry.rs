//! Component registry for tracking initialized hardware and runtime status.
//!
//! Availability means the firmware successfully configured the component's
//! interface. GPIO/PWM setup alone cannot physically detect an LED or servo.

use core::cell::RefCell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use smart_lock_core::{ComponentId, ComponentStatus, LedStatus, LockState, Rgb};

#[derive(Clone, Copy)]
struct RegistrySnapshot {
    available: [bool; ComponentId::COUNT],
    led_status: Option<LedStatus>,
    lock_state: LockState,
    revision: u32,
}

/// Registry tracking configured component interfaces and runtime state.
///
/// This struct is designed to be stored in a static location and shared
/// across tasks via `&'static` references.
pub struct ComponentRegistry {
    snapshot: Mutex<CriticalSectionRawMutex, RefCell<RegistrySnapshot>>,
}

impl ComponentRegistry {
    /// Create a new registry with all components marked as unavailable.
    pub const fn new() -> Self {
        Self {
            snapshot: Mutex::new(RefCell::new(RegistrySnapshot {
                available: [false; ComponentId::COUNT],
                led_status: None,
                lock_state: LockState::Unknown,
                revision: 0,
            })),
        }
    }

    /// Mark a component interface as configured and available to firmware.
    ///
    /// For GPIO-only devices such as the LED and servo, this does not prove
    /// that the physical device is connected; it records successful peripheral
    /// initialization.
    pub fn mark_available(&self, id: ComponentId) {
        self.snapshot.lock(|cell| {
            let mut snapshot = cell.borrow_mut();
            if !snapshot.available[id.as_index()] {
                snapshot.available[id.as_index()] = true;
                if id == ComponentId::Led && snapshot.led_status.is_none() {
                    snapshot.led_status = Some(LedStatus {
                        current_color: Rgb::OFF,
                    });
                }
                snapshot.revision = snapshot.revision.wrapping_add(1);
            }
        });
    }

    /// Check if a component is available.
    pub fn is_available(&self, id: ComponentId) -> bool {
        self.snapshot
            .lock(|cell| cell.borrow().available[id.as_index()])
    }

    /// Update the LED status (color).
    pub fn update_led_status(&self, color: Rgb) {
        self.snapshot.lock(|cell| {
            let mut snapshot = cell.borrow_mut();
            let status = Some(LedStatus {
                current_color: color,
            });
            if snapshot.led_status != status {
                snapshot.led_status = status;
                snapshot.revision = snapshot.revision.wrapping_add(1);
            }
        });
    }

    /// Copy in the lock controller's state. Returns whether it changed.
    pub(super) fn update_lock_state(&self, state: LockState) -> bool {
        self.snapshot.lock(|cell| {
            let mut snapshot = cell.borrow_mut();
            let changed = snapshot.lock_state != state;
            if changed {
                snapshot.lock_state = state;
                snapshot.revision = snapshot.revision.wrapping_add(1);
            }
            changed
        })
    }

    /// The lock state last published by the lock controller.
    pub fn lock_state(&self) -> LockState {
        self.snapshot.lock(|cell| cell.borrow().lock_state)
    }

    /// Monotonic wrapping revision for consumers that poll for changes.
    pub fn revision(&self) -> u32 {
        self.snapshot.lock(|cell| cell.borrow().revision)
    }

    /// Get the current component status for reporting.
    pub fn status(&self) -> ComponentStatus {
        self.snapshot.lock(|cell| {
            let snapshot = *cell.borrow();
            ComponentStatus {
                button: snapshot.available[ComponentId::Button.as_index()],
                led: if snapshot.available[ComponentId::Led.as_index()] {
                    snapshot.led_status
                } else {
                    None
                },
                servo: snapshot.available[ComponentId::Servo.as_index()],
                nfc: snapshot.available[ComponentId::Nfc.as_index()],
                uwb: snapshot.available[ComponentId::Uwb.as_index()],
                secure_element: snapshot.available[ComponentId::SecureElement.as_index()],
                reed_switch: snapshot.available[ComponentId::ReedSwitch.as_index()],
            }
        })
    }
}

impl Default for ComponentRegistry {
    fn default() -> Self {
        Self::new()
    }
}
