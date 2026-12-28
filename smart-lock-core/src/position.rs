//! Lock position, read from two switches on the thumb turn.

/// How long a switch reading must hold before it counts.
pub const DEBOUNCE_MS: u64 = 50;

/// One raw reading of the two thumb-turn switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct SwitchReading {
    /// The switch at the locked end is on.
    pub locked: bool,
    /// The switch at the unlocked end is on.
    pub unlocked: bool,
}

/// Where the thumb turn is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Position {
    /// No switches are fitted, or they contradict each other.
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
            (true, false) => Position::Locked,
            (false, true) => Position::Unlocked,
            (false, false) => Position::Between,
            // Both ends at once is impossible, so a switch or wire has failed.
            (true, true) => Position::Unknown,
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
        locked: true,
        unlocked: false,
    };
    const UNLOCKED: SwitchReading = SwitchReading {
        locked: false,
        unlocked: true,
    };
    const NEITHER: SwitchReading = SwitchReading {
        locked: false,
        unlocked: false,
    };
    const BOTH: SwitchReading = SwitchReading {
        locked: true,
        unlocked: true,
    };

    #[test]
    fn test_switches_map_to_positions() {
        assert_eq!(Position::from(LOCKED), Position::Locked);
        assert_eq!(Position::from(UNLOCKED), Position::Unlocked);
        assert_eq!(Position::from(NEITHER), Position::Between);
        assert_eq!(Position::from(BOTH), Position::Unknown);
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
    fn test_only_the_two_ends_are_settled() {
        assert!(Position::Locked.is_settled());
        assert!(Position::Unlocked.is_settled());
        assert!(!Position::Between.is_settled());
        assert!(!Position::Unknown.is_settled());
    }
}
