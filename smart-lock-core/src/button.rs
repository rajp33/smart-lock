//! What a press of the inside button means, from how long it is held.

/// Holding the button this long is no longer a short press.
pub const LONG_PRESS_MS: u64 = 3_000;

/// Holding the button this long asks for a reset.
pub const RESET_HOLD_MS: u64 = 10_000;

/// Something the button did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum ButtonEvent {
    /// The button went down.
    Pressed,
    /// The button has been down for [`LONG_PRESS_MS`].
    LongPress,
    /// The button has been down for [`RESET_HOLD_MS`].
    ResetHold,
    /// The button came up again before [`LONG_PRESS_MS`]. This moves the lock.
    ShortPress {
        /// How long it was down.
        held_ms: u64,
    },
    /// The button came up again after [`LONG_PRESS_MS`] or more.
    ReleasedAfterHold {
        /// How long it was down.
        held_ms: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Down since before start-up, such as after a reset hold. Not a press.
    HeldSinceStart,
    Up,
    Down {
        since_ms: u64,
    },
    LongPressed {
        since_ms: u64,
    },
    ResetReported {
        since_ms: u64,
    },
}

/// Turns samples of the button into [`ButtonEvent`]s.
#[derive(Debug)]
pub struct ButtonTracker {
    state: State,
}

impl ButtonTracker {
    /// Create a tracker. It ignores the button until it has been seen up once.
    pub const fn new() -> Self {
        Self {
            state: State::HeldSinceStart,
        }
    }

    /// Add a sample taken at `now_ms`. Gives at most one event per sample.
    pub fn update(&mut self, is_down: bool, now_ms: u64) -> Option<ButtonEvent> {
        let (state, event) = match (self.state, is_down) {
            (State::HeldSinceStart, true) => (State::HeldSinceStart, None),
            (State::HeldSinceStart | State::Up, false) => (State::Up, None),
            (State::Up, true) => (State::Down { since_ms: now_ms }, Some(ButtonEvent::Pressed)),
            (State::Down { since_ms }, true)
                if now_ms.saturating_sub(since_ms) >= LONG_PRESS_MS =>
            {
                (
                    State::LongPressed { since_ms },
                    Some(ButtonEvent::LongPress),
                )
            }
            (State::LongPressed { since_ms }, true)
                if now_ms.saturating_sub(since_ms) >= RESET_HOLD_MS =>
            {
                (
                    State::ResetReported { since_ms },
                    Some(ButtonEvent::ResetHold),
                )
            }
            (
                state @ (State::Down { .. }
                | State::LongPressed { .. }
                | State::ResetReported { .. }),
                true,
            ) => (state, None),
            (
                State::Down { since_ms }
                | State::LongPressed { since_ms }
                | State::ResetReported { since_ms },
                false,
            ) => {
                // The time decides, not whether a sample saw the long press.
                let held_ms = now_ms.saturating_sub(since_ms);
                let event = if held_ms < LONG_PRESS_MS {
                    ButtonEvent::ShortPress { held_ms }
                } else {
                    ButtonEvent::ReleasedAfterHold { held_ms }
                };
                (State::Up, Some(event))
            }
        };
        self.state = state;
        event
    }
}

impl Default for ButtonTracker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tracker whose button went down at 1000 ms.
    fn pressed() -> ButtonTracker {
        let mut button = ButtonTracker::new();
        assert_eq!(button.update(false, 0), None);
        assert_eq!(button.update(true, 1_000), Some(ButtonEvent::Pressed));
        button
    }

    #[test]
    fn test_short_press_is_reported_on_release() {
        let mut button = pressed();
        assert_eq!(button.update(true, 1_100), None);
        assert_eq!(
            button.update(false, 1_120),
            Some(ButtonEvent::ShortPress { held_ms: 120 })
        );
        assert_eq!(button.update(false, 1_140), None);
    }

    #[test]
    fn test_button_held_since_start_up_is_not_a_press() {
        let mut button = ButtonTracker::new();
        for now_ms in [20, 1_000, 3_500, 11_000] {
            assert_eq!(button.update(true, now_ms), None);
        }
        assert_eq!(button.update(false, 11_020), None);
        assert_eq!(button.update(true, 12_000), Some(ButtonEvent::Pressed));
    }

    #[test]
    fn test_hold_seen_only_at_release_is_not_a_short_press() {
        let mut button = pressed();
        assert_eq!(button.update(true, 3_980), None);
        assert_eq!(
            button.update(false, 4_000),
            Some(ButtonEvent::ReleasedAfterHold { held_ms: 3_000 })
        );
    }

    #[test]
    fn test_long_press_and_reset_are_each_reported_once() {
        let mut button = pressed();
        assert_eq!(button.update(true, 3_999), None);
        assert_eq!(button.update(true, 4_000), Some(ButtonEvent::LongPress));
        assert_eq!(button.update(true, 4_020), None);
        assert_eq!(button.update(true, 10_999), None);
        assert_eq!(button.update(true, 11_000), Some(ButtonEvent::ResetHold));
        assert_eq!(button.update(true, 25_000), None);
        assert_eq!(
            button.update(false, 25_020),
            Some(ButtonEvent::ReleasedAfterHold { held_ms: 24_020 })
        );
    }
}
