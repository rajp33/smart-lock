//! The two thumb-turn position switches.
//!
//! Each switch pulls its line low when it sees the magnet. It must also drive
//! the line high otherwise, through a push-pull output or a pull-up resistor
//! of about 10 kOhm at the switch, or it reads as disconnected.

use embassy_time::Timer;
use esp_hal::gpio::{Input, InputConfig, InputPin, Pull};
use smart_lock_core::{SwitchLine, SwitchReading};

/// Time for a line to follow a changed pull (about 45 kOhm and the wire).
const PULL_SETTLE_US: u64 = 50;

/// The inputs of the two thumb-turn switches.
pub struct PositionSwitches {
    locked: Input<'static>,
    unlocked: Input<'static>,
}

impl PositionSwitches {
    /// Set up the inputs for the locked-end and unlocked-end switches.
    pub fn new(locked: impl InputPin + 'static, unlocked: impl InputPin + 'static) -> Self {
        let config = InputConfig::default().with_pull(Pull::Up);
        Self {
            locked: Input::new(locked, config),
            unlocked: Input::new(unlocked, config),
        }
    }

    /// Read both switches, telling a missing switch from one that is off.
    pub async fn read(&mut self) -> SwitchReading {
        let (locked_up, unlocked_up) = self.levels(Pull::Up).await;
        let (locked_down, unlocked_down) = self.levels(Pull::Down).await;
        SwitchReading {
            locked: SwitchLine::from_levels(locked_up, locked_down),
            unlocked: SwitchLine::from_levels(unlocked_up, unlocked_down),
        }
    }

    async fn levels(&mut self, pull: Pull) -> (bool, bool) {
        let config = InputConfig::default().with_pull(pull);
        self.locked.apply_config(&config);
        self.unlocked.apply_config(&config);
        Timer::after_micros(PULL_SETTLE_US).await;
        (self.locked.is_high(), self.unlocked.is_high())
    }
}
