//! Property-based tests for the lock state machine.
//!
//! These tests assert invariants that must hold across *all* (state, command)
//! inputs, not just the hand-picked pairs in the unit tests.

use proptest::prelude::*;
use smart_lock_core::{LockCommand, LockState};

fn any_state() -> impl Strategy<Value = LockState> {
    prop_oneof![
        Just(LockState::Unknown),
        Just(LockState::Locked),
        Just(LockState::Unlocked),
        Just(LockState::Locking),
        Just(LockState::Unlocking),
        Just(LockState::Error),
    ]
}

fn any_command() -> impl Strategy<Value = LockCommand> {
    prop_oneof![
        Just(LockCommand::Lock),
        Just(LockCommand::Unlock),
        Just(LockCommand::Reset),
    ]
}

/// Returns true if `(state, command)` is an intentional no-op in the state machine.
fn is_no_op(state: LockState, command: LockCommand) -> bool {
    matches!(
        (state, command),
        (LockState::Locked, LockCommand::Lock)
            | (LockState::Unlocked, LockCommand::Unlock)
            | (LockState::Error, LockCommand::Lock)
            | (LockState::Error, LockCommand::Unlock)
    )
}

proptest! {
    #[test]
    fn reset_from_any_state_yields_locked(state in any_state()) {
        prop_assert_eq!(state.apply_command(LockCommand::Reset), LockState::Locked);
    }

    #[test]
    fn apply_command_never_panics(state in any_state(), command in any_command()) {
        let _ = state.apply_command(command);
    }

    #[test]
    fn apply_command_is_deterministic(state in any_state(), command in any_command()) {
        prop_assert_eq!(state.apply_command(command), state.apply_command(command));
    }

    #[test]
    fn no_op_transitions_preserve_state(state in any_state(), command in any_command()) {
        prop_assume!(is_no_op(state, command));
        prop_assert_eq!(state.apply_command(command), state);
    }

    #[test]
    fn reset_is_the_only_escape_from_error(command in any_command()) {
        let next = LockState::Error.apply_command(command);
        match command {
            LockCommand::Reset => prop_assert_eq!(next, LockState::Locked),
            _ => prop_assert_eq!(next, LockState::Error),
        }
    }

    #[test]
    fn transitioning_states_ignore_movement_commands(command in any_command()) {
        prop_assume!(!matches!(command, LockCommand::Reset));
        prop_assert_eq!(LockState::Locking.apply_command(command), LockState::Locking);
        prop_assert_eq!(LockState::Unlocking.apply_command(command), LockState::Unlocking);
    }

    #[test]
    fn completion_only_changes_transitioning_states(state in any_state()) {
        let completed = state.complete_transition();
        match state {
            LockState::Locking => prop_assert_eq!(completed, LockState::Locked),
            LockState::Unlocking => prop_assert_eq!(completed, LockState::Unlocked),
            _ => prop_assert_eq!(completed, state),
        }
    }
}
