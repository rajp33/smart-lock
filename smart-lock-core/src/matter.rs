//! Translation between the lock's own terms and Matter's door lock values.
//!
//! The numbers come from the Door Lock cluster. They are kept here, without a
//! Matter dependency, so the mapping can be tested on a computer.

use crate::controller::{Cause, LockStatus};
use crate::permission::{Action, Requester};

/// Matter `LockState` value, or `None` for null.
pub const fn lock_state(status: LockStatus) -> Option<u8> {
    match status {
        LockStatus::Unknown => None,
        LockStatus::NotFullyLocked => Some(0),
        LockStatus::Locked => Some(1),
        LockStatus::Unlocked => Some(2),
    }
}

/// Matter `LockOperationTypeEnum` value.
pub const fn operation_type(action: Action) -> u8 {
    match action {
        Action::Lock => 0,
        Action::Unlock => 1,
    }
}

/// Matter `OperationSourceEnum` value.
pub const fn operation_source(cause: Cause) -> u8 {
    match cause {
        Cause::Manual => 1,
        Cause::Requested(Requester::OpenBluetooth | Requester::Phone(_)) => 2,
        Cause::Requested(Requester::Button) => 5,
        Cause::Requested(Requester::MatterHome { .. } | Requester::MatterPairing) => 7,
    }
}

/// `SupportedOperatingModes`: Normal and No Remote Lock/Unlock.
///
/// Matter inverts this bitmap: a cleared bit means the mode is supported.
pub const SUPPORTED_OPERATING_MODES: u16 = 0xFFF6;

/// The operating modes this lock supports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum OperatingMode {
    /// Home apps may lock and unlock.
    #[default]
    Normal,
    /// Home apps may not lock or unlock.
    NoRemoteLockUnlock,
}

impl OperatingMode {
    /// Read a Matter `OperatingModeEnum` value. `None` if not supported.
    pub const fn from_matter(value: u8) -> Option<Self> {
        match value {
            0 => Some(OperatingMode::Normal),
            3 => Some(OperatingMode::NoRemoteLockUnlock),
            _ => None,
        }
    }

    /// The Matter `OperatingModeEnum` value.
    pub const fn to_matter(self) -> u8 {
        match self {
            OperatingMode::Normal => 0,
            OperatingMode::NoRemoteLockUnlock => 3,
        }
    }

    /// Whether home apps may lock and unlock in this mode.
    pub const fn remote_allowed(self) -> bool {
        match self {
            OperatingMode::Normal => true,
            OperatingMode::NoRemoteLockUnlock => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unknown_position_is_null_not_locked() {
        assert_eq!(lock_state(LockStatus::Unknown), None);
        assert_eq!(lock_state(LockStatus::NotFullyLocked), Some(0));
        assert_eq!(lock_state(LockStatus::Locked), Some(1));
        assert_eq!(lock_state(LockStatus::Unlocked), Some(2));
    }

    #[test]
    fn test_event_source_says_who_moved_the_lock() {
        let home = Requester::MatterHome { fabric: 1, node: 1 };
        assert_eq!(operation_source(Cause::Manual), 1);
        assert_eq!(operation_source(Cause::Requested(Requester::Button)), 5);
        assert_eq!(operation_source(Cause::Requested(home)), 7);
        assert_eq!(operation_type(Action::Lock), 0);
        assert_eq!(operation_type(Action::Unlock), 1);
    }

    #[test]
    fn test_only_supported_modes_are_accepted() {
        for value in 0..=u8::MAX {
            let mode = OperatingMode::from_matter(value);
            let advertised = value < 16 && SUPPORTED_OPERATING_MODES & (1 << value) == 0;
            assert_eq!(mode.is_some(), advertised, "mode {value}");
            if let Some(mode) = mode {
                assert_eq!(mode.to_matter(), value);
            }
        }
    }

    #[test]
    fn test_no_remote_mode_blocks_home_apps() {
        assert!(OperatingMode::Normal.remote_allowed());
        assert!(!OperatingMode::NoRemoteLockUnlock.remote_allowed());
        assert_eq!(OperatingMode::default(), OperatingMode::Normal);
    }
}
