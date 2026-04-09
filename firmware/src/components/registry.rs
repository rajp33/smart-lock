//! Component registry for tracking detected hardware.
//!
//! The registry maintains a fixed-size array of boolean flags indicating
//! which components have been successfully probed and are operational.

use smart_lock_core::{ComponentId, ComponentStatus, LedStatus, Rgb};

/// Registry tracking which hardware components have been detected.
///
/// This struct is designed to be stored in a static location and shared
/// across tasks via `&'static` references.
pub struct ComponentRegistry {
    detected: [bool; ComponentId::COUNT],
    led_status: Option<LedStatus>,
}

impl ComponentRegistry {
    /// Create a new registry with all components marked as unavailable.
    pub const fn new() -> Self {
        Self {
            detected: [false; ComponentId::COUNT],
            led_status: None,
        }
    }

    /// Mark a component as available/detected.
    pub fn mark_available(&mut self, id: ComponentId) {
        self.detected[id.as_index()] = true;
    }

    /// Check if a component is available.
    pub fn is_available(&self, id: ComponentId) -> bool {
        self.detected[id.as_index()]
    }

    /// Update the LED status (color).
    pub fn update_led_status(&mut self, color: Rgb) {
        self.led_status = Some(LedStatus {
            current_color: color,
        });
    }

    /// Get the current component status for reporting.
    pub fn status(&self) -> ComponentStatus {
        ComponentStatus {
            button: self.is_available(ComponentId::Button),
            led: if self.is_available(ComponentId::Led) {
                self.led_status
            } else {
                None
            },
            servo: self.is_available(ComponentId::Servo),
            nfc: self.is_available(ComponentId::Nfc),
            uwb: self.is_available(ComponentId::Uwb),
            secure_element: self.is_available(ComponentId::SecureElement),
            reed_switch: self.is_available(ComponentId::ReedSwitch),
        }
    }
}

impl Default for ComponentRegistry {
    fn default() -> Self {
        Self::new()
    }
}
