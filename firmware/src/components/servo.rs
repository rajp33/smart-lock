//! Servo motor control for the lock mechanism.
//!
//! This module handles the servo motor that actuates the physical lock.
//! Uses LEDC PWM at 50Hz for standard servo control.

use defmt::{info, warn};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::{Channel, Receiver, Sender};
use embassy_time::{Duration, Timer as EmbassyTimer};
use esp_hal::ledc::timer::Timer;
use esp_hal::ledc::{Ledc, LowSpeed, channel, timer};
use esp_hal_servo::{Servo, ServoConfig};
use smart_lock_core::{ComponentId, LockCommand, LockState};
use static_cell::StaticCell;

use super::ComponentRegistry;
use super::led::{StatusIndication, show_status_with_fallback};

/// Servo angles for lock positions (in degrees)
const LOCKED_ANGLE: f32 = 0.0;
const UNLOCKED_ANGLE: f32 = 90.0;
/// Open-loop settling delay. Completion means this delay elapsed, not that a
/// position sensor confirmed movement.
const SERVO_SETTLING_TIME: Duration = Duration::from_millis(500);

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Why a nonblocking servo movement request was not accepted.
pub enum ServoCommandError {
    /// The servo interface was not configured successfully.
    Unavailable,
    /// Another lock movement is still settling.
    Busy,
    /// The actuator command queue has no capacity.
    QueueFull,
}

/// Channel for sending commands to the servo task.
pub static SERVO_CHANNEL: Channel<CriticalSectionRawMutex, ServoCommand, 4> = Channel::new();

/// Static storage for the timer (needed for lifetime requirements)
static SERVO_TIMER: StaticCell<Timer<'static, LowSpeed>> = StaticCell::new();

/// Handle for an initialized servo motor.
pub struct ServoHandle<'d> {
    servo: Servo<'d, LowSpeed>,
}

impl<'d> ServoHandle<'d> {
    /// Move servo to a specific angle.
    pub fn set_angle(&mut self, angle: f32) {
        self.servo.set_angle(angle);
    }

    /// Lock the door.
    pub fn lock(&mut self) {
        info!("Servo: moving to locked position");
        self.set_angle(LOCKED_ANGLE);
    }

    /// Unlock the door.
    pub fn unlock(&mut self) {
        info!("Servo: moving to unlocked position");
        self.set_angle(UNLOCKED_ANGLE);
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
    use esp_hal::ledc::timer::LSClockSource;
    use esp_hal::ledc::timer::config::Duty;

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
            warn!(
                "Servo timer configuration failed: {:?}",
                defmt::Debug2Format(&e)
            );
            return None;
        }
    };

    // Create servo
    match Servo::new("lock", config, ledc, timer, channel::Number::Channel0, pin) {
        Ok(servo) => {
            info!("Servo interface: LEDC configured (physical presence not detectable)");
            Some(ServoHandle { servo })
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

    // Establish a startup position if no command was already queued by main.
    // There is no position sensor, so this is an open-loop completion claim.
    if registry.lock_state() == LockState::Unknown {
        registry.update_lock_state(LockState::Locking);
        handle.lock();
        EmbassyTimer::after(SERVO_SETTLING_TIME).await;
        registry.update_lock_state(LockState::Locked);
        show_status_with_fallback(registry, StatusIndication::Locked);
    }

    let receiver: Receiver<'_, CriticalSectionRawMutex, ServoCommand, 4> = SERVO_CHANNEL.receiver();

    loop {
        let cmd = receiver.receive().await;
        match cmd {
            ServoCommand::Lock => {
                registry.update_lock_state(LockState::Locking);
                handle.lock();
                EmbassyTimer::after(SERVO_SETTLING_TIME).await;
                registry.update_lock_state(LockState::Locking.complete_transition());
                show_status_with_fallback(registry, StatusIndication::Locked);
            }
            ServoCommand::Unlock => {
                registry.update_lock_state(LockState::Unlocking);
                handle.unlock();
                EmbassyTimer::after(SERVO_SETTLING_TIME).await;
                registry.update_lock_state(LockState::Unlocking.complete_transition());
                show_status_with_fallback(registry, StatusIndication::Unlocked);
            }
            ServoCommand::SetAngle(angle) => {
                handle.set_angle(angle);
                registry.update_lock_state(LockState::Unknown);
            }
        }

        // Suppress unused warning
        let _ = registry.is_available(ComponentId::Servo);
    }
}

/// Send a lock command with fallback logging if servo unavailable.
pub fn request_lock(registry: &ComponentRegistry) -> Result<(), ServoCommandError> {
    request_movement(registry, LockCommand::Lock, ServoCommand::Lock)
}

/// Send an unlock command with fallback logging if servo unavailable.
pub fn request_unlock(registry: &ComponentRegistry) -> Result<(), ServoCommandError> {
    request_movement(registry, LockCommand::Unlock, ServoCommand::Unlock)
}

fn request_movement(
    registry: &ComponentRegistry,
    command: LockCommand,
    servo_command: ServoCommand,
) -> Result<(), ServoCommandError> {
    if !registry.is_available(ComponentId::Servo) {
        return Err(ServoCommandError::Unavailable);
    }
    let current = registry.lock_state();
    let next = current.apply_command(command);
    if next == current {
        return if current.is_transitioning() {
            Err(ServoCommandError::Busy)
        } else {
            Ok(())
        };
    }
    SERVO_CHANNEL
        .try_send(servo_command)
        .map_err(|_| ServoCommandError::QueueFull)?;
    registry.update_lock_state(current.apply_accepted_command(command, true));
    show_status_with_fallback(registry, StatusIndication::Processing);
    Ok(())
}

/// Compatibility wrapper for startup and existing callers.
pub fn lock_with_fallback(registry: &ComponentRegistry) {
    if let Err(error) = request_lock(registry) {
        warn!("Lock request failed: {:?}", defmt::Debug2Format(&error));
    }
}

/// Compatibility wrapper for existing callers.
pub fn unlock_with_fallback(registry: &ComponentRegistry) {
    if let Err(error) = request_unlock(registry) {
        warn!("Unlock request failed: {:?}", defmt::Debug2Format(&error));
    }
}

/// Get a sender for the servo command channel.
pub fn servo_sender() -> Sender<'static, CriticalSectionRawMutex, ServoCommand, 4> {
    SERVO_CHANNEL.sender()
}
