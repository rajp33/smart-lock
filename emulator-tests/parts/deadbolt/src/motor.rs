//! What turns the thumb turn: a hobby servo.
//!
//! The rest of the part only asks where the motor pushes and how fast. Another
//! motor, such as a gearmotor on two pins, replaces this file and the claims
//! in `lib.rs`.

use esp_part::prelude::*;

/// Periods on which a hobby servo holds its position, 330 Hz to 40 Hz.
const HOLDING_PERIODS_NS: core::ops::RangeInclusive<u64> = 3_030_303..=25_000_000;

/// A servo on one signal pin.
pub struct Servo {
    pin: Option<u32>,
    /// Pulse widths at the two ends of the travel.
    pulse_ns: (u64, u64),
    travel_deg: f64,
    /// Degrees per second.
    pub speed: f64,
    target_deg: Option<f64>,
    /// How often the motor was switched on, or sent somewhere else while on.
    pub moves: u32,
}

impl Servo {
    /// Read the wiring and the servo's data from the board file.
    pub fn new(config: &PartConfig) -> Self {
        let setting = |name: &str, default: u32| config.pins.get(name).copied().unwrap_or(default);
        Self {
            pin: config.pins.get("SERVO").copied(),
            pulse_ns: (
                u64::from(setting("MIN_PULSE_US", 500)) * 1000,
                u64::from(setting("MAX_PULSE_US", 2400)) * 1000,
            ),
            travel_deg: f64::from(setting("TRAVEL_DEG", 180)),
            speed: f64::from(setting("DEG_PER_S", 600)),
            target_deg: None,
            moves: 0,
        }
    }

    /// What the emulator has to tell this motor about.
    pub fn claim(&self) -> Option<Claim> {
        self.pin.and_then(reads_pwm_pin)
    }

    /// Where the motor pushes to, or `None` while it is off and turns freely.
    pub fn target(&self) -> Option<f64> {
        self.target_deg
    }

    /// The waveform on a pin changed.
    pub fn on_pwm(&mut self, state: &PwmState) {
        if Some(state.pin) != self.pin {
            return;
        }
        let driven = HOLDING_PERIODS_NS.contains(&state.period_ns)
            && state.high_ns > 0
            && state.high_ns < state.period_ns;
        let target = driven.then(|| {
            let (min, max) = self.pulse_ns;
            let along = (state.high_ns.clamp(min, max) - min) as f64 / (max - min) as f64;
            along * self.travel_deg
        });
        if target.is_some() && target != self.target_deg {
            self.moves += 1;
        }
        self.target_deg = target;
    }
}
