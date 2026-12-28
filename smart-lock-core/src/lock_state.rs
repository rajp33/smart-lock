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
    /// Begin applying a command and return the resulting runtime state.
    ///
    /// Movement commands are only accepted from a settled state. Completion is
    /// represented separately by [`Self::complete_transition`], so callers do
    /// not have to infer physical feedback from receiving another command.
    pub fn apply_command(self, command: LockCommand) -> Self {
        match (self, command) {
            // Reset always goes to locked from any state
            (_, LockCommand::Reset) => LockState::Locked,

            // Valid state transitions
            (LockState::Unknown, LockCommand::Lock) => LockState::Locking,
            (LockState::Unknown, LockCommand::Unlock) => LockState::Unlocking,
            (LockState::Locked, LockCommand::Unlock) => LockState::Unlocking,
            (LockState::Unlocked, LockCommand::Lock) => LockState::Locking,

            // Invalid transitions maintain current state
            (state, _) => state,
        }
    }

    /// Apply a command only after its actuator work has been accepted.
    ///
    /// This small boundary keeps queue backpressure from being reported as a
    /// state transition by transport- or hardware-specific callers.
    pub fn apply_accepted_command(self, command: LockCommand, accepted: bool) -> Self {
        if accepted {
            self.apply_command(command)
        } else {
            self
        }
    }

    /// Complete an in-progress movement after the actuator's settling time.
    ///
    /// This indicates command completion, not confirmation from a position
    /// sensor. Settled and error states are unchanged.
    pub const fn complete_transition(self) -> Self {
        match self {
            LockState::Locking => LockState::Locked,
            LockState::Unlocking => LockState::Unlocked,
            state => state,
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
        state = state.complete_transition();
        assert_eq!(state, LockState::Unlocked);
        assert!(!state.is_locked());
        assert!(!state.is_transitioning());

        // Start locking
        state = state.apply_command(LockCommand::Lock);
        assert_eq!(state, LockState::Locking);
        assert!(state.is_transitioning());

        // Complete locking
        state = state.complete_transition();
        assert_eq!(state, LockState::Locked);
        assert!(state.is_locked());
    }

    #[test]
    fn test_reset_command() {
        let states = [
            LockState::Unknown,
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

        // Commands cannot claim a movement has completed.
        assert_eq!(
            LockState::Unlocking.apply_command(LockCommand::Unlock),
            LockState::Unlocking
        );
        assert_eq!(
            LockState::Locking.apply_command(LockCommand::Lock),
            LockState::Locking
        );
    }

    #[test]
    fn test_complete_transition() {
        assert_eq!(LockState::Locking.complete_transition(), LockState::Locked);
        assert_eq!(
            LockState::Unlocking.complete_transition(),
            LockState::Unlocked
        );
        assert_eq!(LockState::Error.complete_transition(), LockState::Error);
    }

    #[test]
    fn rejected_command_preserves_authoritative_state() {
        assert_eq!(
            LockState::Locked.apply_accepted_command(LockCommand::Unlock, false),
            LockState::Locked
        );
        assert_eq!(
            LockState::Locked.apply_accepted_command(LockCommand::Unlock, true),
            LockState::Unlocking
        );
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
