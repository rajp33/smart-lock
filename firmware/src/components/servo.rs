//! Servo motor control for the lock mechanism.
//!
//! This module handles the servo motor that actuates the physical lock.
//! Uses LEDC PWM at 50Hz for standard servo control.

use defmt::{info, warn};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::{Channel, Receiver, Sender};
use esp_hal::ledc::{channel, timer, Ledc, LowSpeed};
use esp_hal::ledc::timer::Timer;
use esp_hal_servo::{Servo, ServoConfig};
use smart_lock_core::ComponentId;
use static_cell::StaticCell;

use super::led::{show_status_with_fallback, StatusIndication};
use super::ComponentRegistry;

/// Servo angles for lock positions (in degrees)
const LOCKED_ANGLE: f32 = 0.0;
const UNLOCKED_ANGLE: f32 = 90.0;

/// Commands that can be sent to the servo task.
#[derive(Debug, Clone, Copy)]
pub enum ServoCommand {
    /// Lock the door (move to locked position)
    Lock,
    /// Unlock the door (move to unlocked position)
    Unlock,
    /// Set a specific angle (for calibration)
    SetAngle(f32),
}

/// Current servo/lock position state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServoPosition {
    #[default]
    Unknown,
    Locked,
    Unlocked,
    Moving,
}

/// Channel for sending commands to the servo task.
pub static SERVO_CHANNEL: Channel<CriticalSectionRawMutex, ServoCommand, 4> = Channel::new();

/// Static storage for the timer (needed for lifetime requirements)
static SERVO_TIMER: StaticCell<Timer<'static, LowSpeed>> = StaticCell::new();

/// Handle for an initialized servo motor.
pub struct ServoHandle<'d> {
    servo: Servo<'d, LowSpeed>,
    position: ServoPosition,
}

impl<'d> ServoHandle<'d> {
    /// Move servo to a specific angle.
    pub fn set_angle(&mut self, angle: f32) {
        self.position = ServoPosition::Moving;
        self.servo.set_angle(angle);
    }

    /// Lock the door.
    pub fn lock(&mut self) {
        info!("Servo: moving to locked position");
        self.set_angle(LOCKED_ANGLE);
        self.position = ServoPosition::Locked;
    }

    /// Unlock the door.
    pub fn unlock(&mut self) {
        info!("Servo: moving to unlocked position");
        self.set_angle(UNLOCKED_ANGLE);
        self.position = ServoPosition::Unlocked;
    }

    /// Get current position.
    pub fn position(&self) -> ServoPosition {
        self.position
    }
}

/// Probe for a servo motor on the given GPIO pin using LEDC PWM.
///
/// Returns `Some(ServoHandle)` if the LEDC peripheral can be configured,
/// or `None` if initialization fails.
///
/// Note: This function can only be called once due to the static timer storage.
pub fn probe_servo(
    ledc: &'static mut Ledc<'static>,
    pin: impl esp_hal::gpio::OutputPin + 'static,
) -> Option<ServoHandle<'static>> {
    use esp_hal::ledc::timer::config::Duty;
    use esp_hal::ledc::timer::LSClockSource;

    // Configure servo with SG90 settings
    let config = ServoConfig::sg90(Duty::Duty12Bit);

    // Configure timer and store in static cell
    let timer = match config.configure_timer::<LowSpeed>(
        ledc,
        timer::Number::Timer0,
        LSClockSource::APBClk,
    ) {
        Ok(t) => SERVO_TIMER.init(t),
        Err(e) => {
            warn!("Servo timer configuration failed: {:?}", defmt::Debug2Format(&e));
            return None;
        }
    };

    // Create servo
    match Servo::new(
        "lock",
        config,
        ledc,
        timer,
        channel::Number::Channel0,
        pin,
    ) {
        Ok(servo) => {
            info!("Servo probe: LEDC configured successfully");
            Some(ServoHandle {
                servo,
                position: ServoPosition::Unknown,
            })
        }
        Err(e) => {
            warn!("Servo probe failed: {:?}", defmt::Debug2Format(&e));
            None
        }
    }
}

/// Embassy task that handles servo commands and manages lock state.
#[embassy_executor::task]
pub async fn servo_task(registry: &'static ComponentRegistry, mut handle: ServoHandle<'static>) {
    info!("Servo task started");

    // Move to locked position on startup
    handle.lock();

    let receiver: Receiver<'_, CriticalSectionRawMutex, ServoCommand, 4> = SERVO_CHANNEL.receiver();

    loop {
        let cmd = receiver.receive().await;
        match cmd {
            ServoCommand::Lock => {
                handle.lock();
                show_status_with_fallback(registry, StatusIndication::Locked);
            }
            ServoCommand::Unlock => {
                handle.unlock();
                show_status_with_fallback(registry, StatusIndication::Unlocked);
            }
            ServoCommand::SetAngle(angle) => {
                handle.set_angle(angle);
            }
        }

        // Suppress unused warning
        let _ = registry.is_available(ComponentId::Servo);
    }
}

/// Send a lock command with fallback logging if servo unavailable.
pub fn lock_with_fallback(registry: &ComponentRegistry) {
    if registry.is_available(ComponentId::Servo) {
        if SERVO_CHANNEL.try_send(ServoCommand::Lock).is_err() {
            warn!("Servo channel full, lock command dropped");
        }
    } else {
        info!("Lock command (no servo available)");
    }
}

/// Send an unlock command with fallback logging if servo unavailable.
pub fn unlock_with_fallback(registry: &ComponentRegistry) {
    if registry.is_available(ComponentId::Servo) {
        if SERVO_CHANNEL.try_send(ServoCommand::Unlock).is_err() {
            warn!("Servo channel full, unlock command dropped");
        }
    } else {
        info!("Unlock command (no servo available)");
    }
}

/// Get a sender for the servo command channel.
pub fn servo_sender() -> Sender<'static, CriticalSectionRawMutex, ServoCommand, 4> {
    SERVO_CHANNEL.sender()
}
