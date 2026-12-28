//! Component detection types for the smart lock system.
//!
//! This module defines hardware-agnostic types for tracking detected components
//! and their status. These types can be used by both the firmware and companion apps.

/// Identifies all possible hardware components in the smart lock system.
///
/// Components are detected at runtime and may or may not be present.
/// The `COUNT` constant provides the total number of components for array sizing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "protocol", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(u8)]
pub enum ComponentId {
    /// Manual button input (DevKit IO0)
    Button = 0,
    /// WS2812B RGB LED for status indication
    Led = 1,
    /// Servo motor for lock mechanism (future)
    Servo = 2,
    /// NFC reader for card/phone unlock (future)
    Nfc = 3,
    /// Ultra-wideband radio for spatial awareness (future)
    Uwb = 4,
    /// Secure element for cryptographic operations (future)
    SecureElement = 5,
    /// Reed switch for door position sensing (future)
    ReedSwitch = 6,
}

impl ComponentId {
    /// Total number of component types
    pub const COUNT: usize = 7;

    /// Get the discriminant value as usize for array indexing
    #[inline]
    pub const fn as_index(self) -> usize {
        self as usize
    }
}

/// RGB color value for LED control
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "protocol", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// Create a new RGB color
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Red color
    pub const RED: Self = Self::new(255, 0, 0);
    /// Green color
    pub const GREEN: Self = Self::new(0, 255, 0);
    /// Blue color
    pub const BLUE: Self = Self::new(0, 0, 255);
    /// White color
    pub const WHITE: Self = Self::new(255, 255, 255);
    /// Off (black)
    pub const OFF: Self = Self::new(0, 0, 0);
}

/// Status information for the LED component
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "protocol", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct LedStatus {
    /// Current color being displayed
    pub current_color: Rgb,
}

/// Aggregated status of all detected components.
///
/// This struct provides a flat representation of component availability
/// suitable for serialization and transmission over BLE/HTTP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "protocol", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct ComponentStatus {
    /// Button is detected and operational
    pub button: bool,
    /// LED is detected and operational (with current status if available)
    pub led: Option<LedStatus>,
    /// Servo is detected and operational
    pub servo: bool,
    /// NFC reader is detected and operational
    pub nfc: bool,
    /// UWB radio is detected and operational
    pub uwb: bool,
    /// Secure element is detected and operational
    pub secure_element: bool,
    /// Reed switch is detected and operational
    pub reed_switch: bool,
}

impl ComponentStatus {
    /// Check if a specific component is available
    pub fn is_available(&self, id: ComponentId) -> bool {
        match id {
            ComponentId::Button => self.button,
            ComponentId::Led => self.led.is_some(),
            ComponentId::Servo => self.servo,
            ComponentId::Nfc => self.nfc,
            ComponentId::Uwb => self.uwb,
            ComponentId::SecureElement => self.secure_element,
            ComponentId::ReedSwitch => self.reed_switch,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_component_id_discriminants() {
        assert_eq!(ComponentId::Button as u8, 0);
        assert_eq!(ComponentId::Led as u8, 1);
        assert_eq!(ComponentId::Servo as u8, 2);
        assert_eq!(ComponentId::Nfc as u8, 3);
        assert_eq!(ComponentId::Uwb as u8, 4);
        assert_eq!(ComponentId::SecureElement as u8, 5);
        assert_eq!(ComponentId::ReedSwitch as u8, 6);
    }

    #[test]
    fn test_component_id_count() {
        assert_eq!(ComponentId::COUNT, 7);
    }

    #[test]
    fn test_component_id_as_index() {
        assert_eq!(ComponentId::Button.as_index(), 0);
        assert_eq!(ComponentId::Led.as_index(), 1);
        assert_eq!(ComponentId::ReedSwitch.as_index(), 6);
    }

    #[test]
    fn test_rgb_colors() {
        assert_eq!(Rgb::RED, Rgb::new(255, 0, 0));
        assert_eq!(Rgb::GREEN, Rgb::new(0, 255, 0));
        assert_eq!(Rgb::BLUE, Rgb::new(0, 0, 255));
        assert_eq!(Rgb::WHITE, Rgb::new(255, 255, 255));
        assert_eq!(Rgb::OFF, Rgb::new(0, 0, 0));
    }

    #[test]
    fn test_component_status_default() {
        let status = ComponentStatus::default();
        assert!(!status.button);
        assert!(status.led.is_none());
        assert!(!status.servo);
        assert!(!status.nfc);
        assert!(!status.uwb);
        assert!(!status.secure_element);
        assert!(!status.reed_switch);
    }

    #[test]
    fn test_component_status_is_available() {
        let mut status = ComponentStatus::default();

        // All should be unavailable by default
        assert!(!status.is_available(ComponentId::Button));
        assert!(!status.is_available(ComponentId::Led));

        // Mark button as available
        status.button = true;
        assert!(status.is_available(ComponentId::Button));

        // Mark LED as available with status
        status.led = Some(LedStatus {
            current_color: Rgb::GREEN,
        });
        assert!(status.is_available(ComponentId::Led));
    }

    #[test]
    fn test_led_status_default() {
        let status = LedStatus::default();
        assert_eq!(status.current_color, Rgb::default());
        assert_eq!(status.current_color, Rgb::new(0, 0, 0));
    }
}
