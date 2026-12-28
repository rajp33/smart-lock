//! Servo motor driver for the lock mechanism.
//!
//! Only the lock task may drive the servo, so everything here that moves it is
//! visible to `components` alone. Ask [`super::lock`] to move the lock.

use defmt::{info, warn};
use esp_hal::gpio::DriveMode;
use esp_hal::ledc::channel::{Channel, ChannelHW, ChannelIFace};
use esp_hal::ledc::timer::{LSClockSource, Timer, config::Duty};
use esp_hal::ledc::{Ledc, LowSpeed, channel, timer};
use esp_hal_servo::ServoConfig;
use smart_lock_core::Action;
use static_cell::StaticCell;

/// Servo angles for lock positions (in degrees)
const LOCKED_ANGLE: f32 = 0.0;
const UNLOCKED_ANGLE: f32 = 90.0;

/// Highest duty value of the 12-bit timer.
const MAX_DUTY: f32 = 4095.0;

/// Static storage for the timer (needed for lifetime requirements)
static SERVO_TIMER: StaticCell<Timer<'static, LowSpeed>> = StaticCell::new();

/// Handle for an initialized servo motor.
pub struct ServoHandle<'d> {
    channel: Channel<'d, LowSpeed>,
    config: ServoConfig,
}

impl ServoHandle<'_> {
    /// Start moving to the target of `action`.
    pub(super) fn drive(&mut self, action: Action) {
        let angle = match action {
            Action::Lock => LOCKED_ANGLE,
            Action::Unlock => UNLOCKED_ANGLE,
        };
        info!("Servo: moving to {}", action);
        let range = self.config.calc_duty_range(MAX_DUTY);
        self.channel
            .set_duty_hw(self.config.angle_to_duty(angle, &range) as u32);
    }

    /// Stop sending pulses, so the servo no longer pushes.
    pub(super) fn release(&mut self) {
        self.channel.set_duty_hw(0);
    }
}

/// Configure the servo output on the given GPIO pin.
///
/// Returns `None` if the LEDC peripheral can't be configured. No pulse is sent
/// until the first allowed request. `esp_hal_servo::Servo` isn't used, because
/// creating one sends the servo to its center position.
///
/// Note: This function can only be called once due to the static timer storage.
pub fn probe_servo(
    ledc: &'static mut Ledc<'static>,
    pin: impl esp_hal::gpio::OutputPin + 'static,
) -> Option<ServoHandle<'static>> {
    let config = ServoConfig::sg90(Duty::Duty12Bit);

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

    let mut channel = ledc.channel(channel::Number::Channel0, pin);
    if let Err(e) = channel.configure(channel::config::Config {
        timer,
        duty_pct: 0,
        drive_mode: DriveMode::PushPull,
    }) {
        warn!("Servo probe failed: {:?}", defmt::Debug2Format(&e));
        return None;
    }
    info!("Servo interface: LEDC configured (physical presence not detectable)");
    Some(ServoHandle { channel, config })
}
