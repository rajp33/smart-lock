/// Represents the current state of the lock
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum LockState {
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

/// Commands that can be sent to the lock
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum LockCommand {
    /// Command to lock
    Lock,
    /// Command to unlock
    Unlock,
    /// Reset to locked state
    Reset,
}

impl LockState {
    /// Apply a command to the current state and return the new state
    pub fn apply_command(self, command: LockCommand) -> Self {
        match (self, command) {
            // Reset always goes to locked from any state
            (_, LockCommand::Reset) => LockState::Locked,

            // Valid state transitions
            (LockState::Locked, LockCommand::Unlock) => LockState::Unlocking,
            (LockState::Unlocked, LockCommand::Lock) => LockState::Locking,

            // Transition completions
            (LockState::Unlocking, _) => LockState::Unlocked,
            (LockState::Locking, _) => LockState::Locked,

            // Invalid transitions maintain current state
            (state, _) => state,
        }
    }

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
    fn test_lock_unlock_cycle() {
        let mut state = LockState::Locked;
        assert!(state.is_locked());
        assert!(!state.is_transitioning());

        // Start unlocking
        state = state.apply_command(LockCommand::Unlock);
        assert_eq!(state, LockState::Unlocking);
        assert!(state.is_transitioning());

        // Complete unlocking
        state = state.apply_command(LockCommand::Unlock);
        assert_eq!(state, LockState::Unlocked);
        assert!(!state.is_locked());
        assert!(!state.is_transitioning());

        // Start locking
        state = state.apply_command(LockCommand::Lock);
        assert_eq!(state, LockState::Locking);
        assert!(state.is_transitioning());

        // Complete locking
        state = state.apply_command(LockCommand::Lock);
        assert_eq!(state, LockState::Locked);
        assert!(state.is_locked());
    }

    #[test]
    fn test_reset_command() {
        let states = [
            LockState::Unlocked,
            LockState::Locking,
            LockState::Unlocking,
            LockState::Error,
        ];

        for state in states {
            let new_state = state.apply_command(LockCommand::Reset);
            assert_eq!(new_state, LockState::Locked);
        }
    }

    #[test]
    fn test_invalid_transitions() {
        // Trying to lock when already locked
        let state = LockState::Locked;
        let new_state = state.apply_command(LockCommand::Lock);
        assert_eq!(new_state, LockState::Locked);

        // Trying to unlock when already unlocked
        let state = LockState::Unlocked;
        let new_state = state.apply_command(LockCommand::Unlock);
        assert_eq!(new_state, LockState::Unlocked);
    }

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
    }

    #[test]
    fn test_is_transitioning_helper() {
        assert!(LockState::Locking.is_transitioning());
        assert!(LockState::Unlocking.is_transitioning());
        assert!(!LockState::Locked.is_transitioning());
        assert!(!LockState::Unlocked.is_transitioning());
        assert!(!LockState::Error.is_transitioning());
    }
}
