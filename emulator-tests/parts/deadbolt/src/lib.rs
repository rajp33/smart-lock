//! The mechanical side of the lock, as a virtual part for the emulator: the
//! thumb turn, the motor that turns it, and the position switch at each end.
//!
//! The switches follow the thumb turn and not the motor's signal, so a jam, a
//! motor that is too slow or somebody turning the lock by hand look to the
//! firmware like they would on a door. README.md lists the pins, the settings
//! and the interactions.

mod motor;

use esp_part::prelude::*;
use motor::Servo;

/// How close to its end the thumb turn has to be for a switch to see the magnet.
const SWITCH_RANGE_DEG: f64 = 5.0;

/// One position switch, which pulls its line low while it sees the magnet.
struct Switch {
    pin: Option<u32>,
    at_deg: f64,
    /// The level last sent to the emulator, `None` before the first.
    sent: Option<bool>,
}

impl Switch {
    fn new(config: &PartConfig, pin: &str, at_deg: f64) -> Self {
        Self {
            pin: config.pins.get(pin).copied(),
            at_deg,
            sent: None,
        }
    }

    fn is_on(&self, angle: f64) -> bool {
        (angle - self.at_deg).abs() <= SWITCH_RANGE_DEG
    }

    fn poll(&mut self, angle: f64, now_ns: u64) -> Option<EmulatorMessage> {
        let level = !self.is_on(angle);
        if self.sent == Some(level) {
            return None;
        }
        self.sent = Some(level);
        Some(drive(self.pin?, level, now_ns))
    }
}

struct Deadbolt {
    motor: Servo,
    locked: Switch,
    unlocked: Switch,
    angle: f64,
    jammed: bool,
    last_ns: u64,
}

impl Default for Deadbolt {
    fn default() -> Self {
        let mut part = Self {
            motor: Servo::new(&PartConfig::default()),
            locked: Switch::new(&PartConfig::default(), "", 0.0),
            unlocked: Switch::new(&PartConfig::default(), "", 0.0),
            angle: 0.0,
            jammed: false,
            last_ns: 0,
        };
        part.configure(&PartConfig::default());
        part
    }
}

impl Deadbolt {
    /// Turn as far as the motor gets by `now_ns`.
    fn advance(&mut self, now_ns: u64) {
        // The clock starts again when the chip restarts.
        let seconds = now_ns.saturating_sub(self.last_ns) as f64 / 1e9;
        self.last_ns = now_ns;
        if let Some(target) = self.motor.target()
            && !self.jammed
        {
            let step = self.motor.speed * seconds;
            self.angle += (target - self.angle).clamp(-step, step);
        }
    }
}

impl Device for Deadbolt {
    const NAME: &'static str = "deadbolt";
    const ON_MESSAGE: bool = true;

    fn configure(&mut self, config: &PartConfig) {
        let angle =
            |name: &str, default: u32| f64::from(config.pins.get(name).copied().unwrap_or(default));
        self.motor = Servo::new(config);
        self.locked = Switch::new(config, "LOCKED", angle("LOCKED_AT_DEG", 0));
        self.unlocked = Switch::new(config, "UNLOCKED", angle("UNLOCKED_AT_DEG", 90));
        // Halfway, so that neither switch is on until something turns it.
        self.angle = (self.locked.at_deg + self.unlocked.at_deg) / 2.0;
    }

    fn claims(&self) -> Vec<Claim> {
        let switches = [self.locked.pin, self.unlocked.pin];
        switches
            .into_iter()
            .filter_map(|pin| pin.and_then(drives_pin))
            .chain(self.motor.claim())
            .collect()
    }

    fn on_pwm(&mut self, state: &PwmState) {
        self.motor.on_pwm(state);
    }

    fn on_input(&mut self, name: &str) {
        match name {
            "lock" => self.angle = self.locked.at_deg,
            "unlock" => self.angle = self.unlocked.at_deg,
            "jam" => self.jammed = true,
            "free" => self.jammed = false,
            _ => {
                if let Some(("angle", angle)) = set_value(name) {
                    self.angle = angle;
                }
            }
        }
    }

    fn poll(&mut self, now_ns: u64) -> Option<EmulatorMessage> {
        self.advance(now_ns);
        let angle = self.angle;
        self.locked
            .poll(angle, now_ns)
            .or_else(|| self.unlocked.poll(angle, now_ns))
    }

    fn state(&self) -> Option<State> {
        Some(
            State::new()
                .set("angle", format!("{:.1}", self.angle))
                .set("locked", self.locked.is_on(self.angle))
                .set("unlocked", self.unlocked.is_on(self.angle))
                .set("driven", self.motor.target().is_some())
                .set("moves", self.motor.moves)
                .set("jammed", self.jammed),
        )
    }
}

esp_part::export_part!(Deadbolt, buffer = 512);

#[cfg(test)]
mod tests {
    use super::*;
    use esp_part::Payload;

    const PERIOD_NS: u64 = 20_000_000;
    const TO_LOCKED_NS: u64 = 500_000;
    const TO_UNLOCKED_NS: u64 = 1_450_000;

    fn wired() -> Deadbolt {
        let pins = [("SERVO", 22), ("LOCKED", 20), ("UNLOCKED", 21)];
        let mut part = Deadbolt::default();
        part.configure(&PartConfig {
            pins: pins.map(|(name, pin)| (name.to_string(), pin)).into(),
            ..Default::default()
        });
        part
    }

    fn pulse(part: &mut Deadbolt, high_ns: u64) {
        part.on_pwm(&PwmState {
            pin: 22,
            period_ns: PERIOD_NS,
            high_ns,
        });
    }

    /// The levels sent by `now_ns`, as (pin, high).
    fn levels(part: &mut Deadbolt, now_ns: u64) -> Vec<(u32, bool)> {
        std::iter::from_fn(|| part.poll(now_ns))
            .map(|message| match message.payload {
                Some(Payload::GpioDrive(drive)) => (drive.pin, drive.level),
                other => panic!("expected a GpioDrive, got {other:?}"),
            })
            .collect()
    }

    #[test]
    fn test_connected_switches_hold_their_lines_high() {
        let mut part = wired();
        assert_eq!(levels(&mut part, 0), [(20, true), (21, true)]);
        assert_eq!(levels(&mut part, 1), []);
    }

    #[test]
    fn test_motor_needs_time_to_reach_a_switch() {
        let mut part = wired();
        levels(&mut part, 0);
        pulse(&mut part, TO_LOCKED_NS);
        assert_eq!(levels(&mut part, 10_000_000), []);
        assert_eq!(levels(&mut part, 200_000_000), [(20, false)]);
        pulse(&mut part, TO_UNLOCKED_NS);
        assert_eq!(levels(&mut part, 210_000_000), [(20, true)]);
        assert_eq!(levels(&mut part, 500_000_000), [(21, false)]);
        assert_eq!(part.motor.moves, 2);
    }

    #[test]
    fn test_released_motor_leaves_the_thumb_turn_alone() {
        let mut part = wired();
        part.on_input("lock");
        pulse(&mut part, 0);
        levels(&mut part, 1_000_000_000);
        assert_eq!(part.angle, 0.0);
        assert_eq!(part.motor.moves, 0);
    }

    #[test]
    fn test_jam_stops_the_motor_but_not_a_hand() {
        let mut part = wired();
        part.on_input("jam");
        pulse(&mut part, TO_LOCKED_NS);
        assert_eq!(levels(&mut part, 1_000_000_000), [(20, true), (21, true)]);
        part.on_input("unlock");
        assert_eq!(levels(&mut part, 1_000_000_001), [(21, false)]);
    }

    #[test]
    fn test_restart_of_the_clock_does_not_move_it() {
        let mut part = wired();
        levels(&mut part, 5_000_000_000);
        pulse(&mut part, TO_LOCKED_NS);
        assert_eq!(levels(&mut part, 0), []);
        assert_eq!(part.angle, 45.0);
    }
}
