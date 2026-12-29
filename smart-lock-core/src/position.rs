//! Lock position, read from two switches on the thumb turn.

/// How long a switch reading must hold before it counts.
pub const DEBOUNCE_MS: u64 = 50;

/// What one switch line shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum SwitchLine {
    /// The switch sees its magnet.
    On,
    /// The switch is connected and sees no magnet.
    Off,
    /// Nothing drives the line: the switch or its wire is missing.
    Disconnected,
}

impl SwitchLine {
    /// Read an active-low line from its level under each internal pull.
    ///
    /// A connected switch holds its level against both pulls. A line that
    /// follows the pull has nothing connected to it.
    pub const fn from_levels(high_with_pull_up: bool, high_with_pull_down: bool) -> Self {
        match (high_with_pull_up, high_with_pull_down) {
            (false, false) => SwitchLine::On,
            (true, true) => SwitchLine::Off,
            // The second case is a line that changed between the two reads.
            (true, false) | (false, true) => SwitchLine::Disconnected,
        }
    }
}

/// One raw reading of the two thumb-turn switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct SwitchReading {
    /// The switch at the locked end.
    pub locked: SwitchLine,
    /// The switch at the unlocked end.
    pub unlocked: SwitchLine,
}

/// What is wrong with the switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum SwitchFault {
    /// The switch at the locked end is missing or its wire is broken.
    LockedEndDisconnected,
    /// The switch at the unlocked end is missing or its wire is broken.
    UnlockedEndDisconnected,
    /// Neither switch answers.
    BothDisconnected,
    /// Both switches see the magnet, which is impossible.
    Contradiction,
}

impl SwitchReading {
    /// Why this reading gives no position, or `None` if it gives one.
    pub const fn fault(self) -> Option<SwitchFault> {
        match (self.locked, self.unlocked) {
            (SwitchLine::Disconnected, SwitchLine::Disconnected) => {
                Some(SwitchFault::BothDisconnected)
            }
            (SwitchLine::Disconnected, SwitchLine::On | SwitchLine::Off) => {
                Some(SwitchFault::LockedEndDisconnected)
            }
            (SwitchLine::On | SwitchLine::Off, SwitchLine::Disconnected) => {
                Some(SwitchFault::UnlockedEndDisconnected)
            }
            (SwitchLine::On, SwitchLine::On) => Some(SwitchFault::Contradiction),
            (SwitchLine::On, SwitchLine::Off)
            | (SwitchLine::Off, SwitchLine::On)
            | (SwitchLine::Off, SwitchLine::Off) => None,
        }
    }
}

/// Where the thumb turn is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Position {
    /// A switch is missing, or the two contradict each other.
    #[default]
    Unknown,
    /// Fully locked.
    Locked,
    /// Fully unlocked.
    Unlocked,
    /// Neither end has been reached.
    Between,
}

impl Position {
    /// Whether the thumb turn rests at one of its two ends.
    pub const fn is_settled(self) -> bool {
        match self {
            Position::Locked | Position::Unlocked => true,
            Position::Unknown | Position::Between => false,
        }
    }
}

impl From<SwitchReading> for Position {
    fn from(reading: SwitchReading) -> Self {
        match (reading.locked, reading.unlocked) {
            (SwitchLine::On, SwitchLine::Off) => Position::Locked,
            (SwitchLine::Off, SwitchLine::On) => Position::Unlocked,
            (SwitchLine::Off, SwitchLine::Off) => Position::Between,
            // Both ends at once is impossible, so a switch or wire has failed.
            (SwitchLine::On, SwitchLine::On)
            | (SwitchLine::Disconnected, _)
            | (_, SwitchLine::Disconnected) => Position::Unknown,
        }
    }
}

/// Turns raw switch readings into a steady [`Position`].
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct PositionFilter {
    steady: Position,
    candidate: Option<(Position, u64)>,
}

impl PositionFilter {
    /// Create a filter that reports [`Position::Unknown`] until a reading holds.
    pub const fn new() -> Self {
        Self {
            steady: Position::Unknown,
            candidate: None,
        }
    }

    /// Add a reading taken at `now_ms` and return the steady position.
    pub fn update(&mut self, reading: SwitchReading, now_ms: u64) -> Position {
        let position = Position::from(reading);
        if position == self.steady {
            self.candidate = None;
            return self.steady;
        }
        match self.candidate {
            Some((candidate, since_ms)) if candidate == position => {
                if now_ms.saturating_sub(since_ms) >= DEBOUNCE_MS {
                    self.steady = position;
                    self.candidate = None;
                }
            }
            Some(_) | None => self.candidate = Some((position, now_ms)),
        }
        self.steady
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCKED: SwitchReading = SwitchReading {
        locked: SwitchLine::On,
        unlocked: SwitchLine::Off,
    };
    const UNLOCKED: SwitchReading = SwitchReading {
        locked: SwitchLine::Off,
        unlocked: SwitchLine::On,
    };
    const NEITHER: SwitchReading = SwitchReading {
        locked: SwitchLine::Off,
        unlocked: SwitchLine::Off,
    };
    const BOTH: SwitchReading = SwitchReading {
        locked: SwitchLine::On,
        unlocked: SwitchLine::On,
    };

    #[test]
    fn test_switches_map_to_positions() {
        assert_eq!(Position::from(LOCKED), Position::Locked);
        assert_eq!(Position::from(UNLOCKED), Position::Unlocked);
        assert_eq!(Position::from(NEITHER), Position::Between);
        assert_eq!(Position::from(BOTH), Position::Unknown);
    }

    #[test]
    fn test_disconnected_switch_is_never_a_position() {
        for other in [SwitchLine::On, SwitchLine::Off, SwitchLine::Disconnected] {
            for (locked, unlocked) in [
                (SwitchLine::Disconnected, other),
                (other, SwitchLine::Disconnected),
            ] {
                let reading = SwitchReading { locked, unlocked };
                assert_eq!(Position::from(reading), Position::Unknown);
            }
        }
    }

    #[test]
    fn test_line_that_follows_the_pull_is_disconnected() {
        assert_eq!(SwitchLine::from_levels(false, false), SwitchLine::On);
        assert_eq!(SwitchLine::from_levels(true, true), SwitchLine::Off);
        assert_eq!(
            SwitchLine::from_levels(true, false),
            SwitchLine::Disconnected
        );
        assert_eq!(
            SwitchLine::from_levels(false, true),
            SwitchLine::Disconnected
        );
    }

    #[test]
    fn test_reading_counts_only_after_debounce() {
        let mut filter = PositionFilter::new();
        assert_eq!(filter.update(LOCKED, 0), Position::Unknown);
        assert_eq!(filter.update(LOCKED, DEBOUNCE_MS - 1), Position::Unknown);
        assert_eq!(filter.update(LOCKED, DEBOUNCE_MS), Position::Locked);
    }

    #[test]
    fn test_bounce_restarts_debounce() {
        let mut filter = PositionFilter::new();
        filter.update(LOCKED, 0);
        filter.update(NEITHER, 40);
        filter.update(LOCKED, 45);
        assert_eq!(filter.update(LOCKED, 60), Position::Unknown);
        assert_eq!(filter.update(LOCKED, 95), Position::Locked);
    }

    #[test]
    fn test_short_glitch_keeps_steady_position() {
        let mut filter = PositionFilter::new();
        filter.update(LOCKED, 0);
        filter.update(LOCKED, 50);
        assert_eq!(filter.update(NEITHER, 60), Position::Locked);
        assert_eq!(filter.update(LOCKED, 70), Position::Locked);
        // The glitch must not count toward a later one.
        assert_eq!(filter.update(NEITHER, 200), Position::Locked);
    }

    #[test]
    fn test_every_steady_reading_replaces_the_last() {
        const NO_UNLOCKED_SWITCH: SwitchReading = SwitchReading {
            locked: SwitchLine::On,
            unlocked: SwitchLine::Disconnected,
        };
        for (reading, position) in [
            (UNLOCKED, Position::Unlocked),
            (NEITHER, Position::Between),
            (NO_UNLOCKED_SWITCH, Position::Unknown),
        ] {
            let mut filter = PositionFilter::new();
            filter.update(LOCKED, 0);
            assert_eq!(filter.update(LOCKED, 50), Position::Locked);
            filter.update(reading, 100);
            assert_eq!(filter.update(reading, 149), Position::Locked);
            assert_eq!(filter.update(reading, 150), position);
        }
    }

    #[test]
    fn test_fault_exists_exactly_when_the_position_is_unknown() {
        let lines = [SwitchLine::On, SwitchLine::Off, SwitchLine::Disconnected];
        for locked in lines {
            for unlocked in lines {
                let reading = SwitchReading { locked, unlocked };
                assert_eq!(
                    reading.fault().is_some(),
                    Position::from(reading) == Position::Unknown,
                    "{reading:?}"
                );
            }
        }
        assert_eq!(BOTH.fault(), Some(SwitchFault::Contradiction));
    }

    #[test]
    fn test_fault_names_the_switch_at_the_right_end() {
        let missing = SwitchLine::Disconnected;
        for (locked, unlocked, fault) in [
            (missing, SwitchLine::On, SwitchFault::LockedEndDisconnected),
            (
                SwitchLine::On,
                missing,
                SwitchFault::UnlockedEndDisconnected,
            ),
            (missing, missing, SwitchFault::BothDisconnected),
        ] {
            assert_eq!(SwitchReading { locked, unlocked }.fault(), Some(fault));
        }
    }

    #[test]
    fn test_only_the_two_ends_are_settled() {
        assert!(Position::Locked.is_settled());
        assert!(Position::Unlocked.is_settled());
        assert!(!Position::Between.is_settled());
        assert!(!Position::Unknown.is_settled());
    }
}
