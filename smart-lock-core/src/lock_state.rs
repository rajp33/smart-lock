/// Represents the current state of the lock
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "protocol", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum LockState {
    /// Position is not known (for example before startup actuation or after calibration).
    Unknown,
    /// Lock is fully locked
    Locked,
    /// Lock is fully unlocked
    Unlocked,
    /// Lock is in the process of locking
    Locking,
    /// Lock is in the process of unlocking
    Unlocking,
    /// Lock is in an error state
    Error,
}

impl LockState {
    /// Check if the lock is in a locked state
    pub fn is_locked(&self) -> bool {
        matches!(self, LockState::Locked | LockState::Locking)
    }

    /// Check if the lock is currently transitioning
    pub fn is_transitioning(&self) -> bool {
        matches!(self, LockState::Locking | LockState::Unlocking)
    }

    /// Check if the lock is in an error state
    pub fn is_error(&self) -> bool {
        matches!(self, LockState::Error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_state() {
        let state = LockState::Error;
        assert!(state.is_error());
        assert!(!state.is_locked());
        assert!(!state.is_transitioning());
    }

    #[test]
    fn test_is_locked_helper() {
        assert!(LockState::Locked.is_locked());
        assert!(LockState::Locking.is_locked());
        assert!(!LockState::Unlocked.is_locked());
        assert!(!LockState::Unlocking.is_locked());
        assert!(!LockState::Error.is_locked());
        assert!(!LockState::Unknown.is_locked());
    }

    #[test]
    fn test_is_transitioning_helper() {
        assert!(LockState::Locking.is_transitioning());
        assert!(LockState::Unlocking.is_transitioning());
        assert!(!LockState::Locked.is_transitioning());
        assert!(!LockState::Unlocked.is_transitioning());
        assert!(!LockState::Error.is_transitioning());
        assert!(!LockState::Unknown.is_transitioning());
    }
}
