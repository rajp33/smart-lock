//! Translation between the lock's own terms and Matter's door lock values.
//!
//! The numbers come from the Door Lock cluster. They are kept here, without a
//! Matter dependency, so the mapping can be tested on a computer.

use crate::controller::{Cause, LockStatus};
use crate::permission::Requester;

/// Matter `LockState` value, or `None` for null.
pub const fn lock_state(status: LockStatus) -> Option<u8> {
    match status {
        LockStatus::Unknown => None,
        LockStatus::NotFullyLocked => Some(0),
        LockStatus::Locked => Some(1),
        LockStatus::Unlocked => Some(2),
    }
}

/// Matter `OperationSourceEnum` value.
pub const fn operation_source(cause: Cause) -> u8 {
    match cause {
        Cause::Manual => 1,
        Cause::Requested(Requester::OpenBluetooth) => 2,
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

    /// The mode to start in, from the saved value.
    ///
    /// A value that makes no sense keeps home apps out until one of them sets
    /// the mode again.
    pub const fn from_saved(saved: Option<u8>) -> Self {
        match saved {
            None => OperatingMode::Normal,
            Some(value) => match Self::from_matter(value) {
                Some(mode) => mode,
                None => OperatingMode::NoRemoteLockUnlock,
            },
        }
    }

    /// Switch to this mode: save it, then apply it.
    ///
    /// If saving fails, nothing is applied, so the lock never runs in a mode
    /// that a power cut would undo.
    pub fn change_to<E>(
        self,
        save: impl FnOnce(u8) -> Result<(), E>,
        set_remote_allowed: impl FnOnce(bool),
    ) -> Result<(), E> {
        save(self.to_matter())?;
        set_remote_allowed(self.remote_allowed());
        Ok(())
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
    fn test_saved_mode_survives_a_restart() {
        for mode in [OperatingMode::Normal, OperatingMode::NoRemoteLockUnlock] {
            let mut saved = None;
            let mut remote_allowed = None;
            let result: Result<(), ()> = mode.change_to(
                |value| {
                    saved = Some(value);
                    Ok(())
                },
                |allowed| remote_allowed = Some(allowed),
            );
            assert_eq!(result, Ok(()));
            assert_eq!(remote_allowed, Some(mode.remote_allowed()));
            assert_eq!(OperatingMode::from_saved(saved), mode);
        }
        assert_eq!(OperatingMode::from_saved(None), OperatingMode::Normal);
    }

    #[test]
    fn test_damaged_saved_mode_keeps_home_apps_out() {
        assert_eq!(
            OperatingMode::from_saved(Some(0xFF)),
            OperatingMode::NoRemoteLockUnlock
        );
    }

    #[test]
    fn test_mode_is_not_applied_when_saving_fails() {
        let mut applied = false;
        let result = OperatingMode::Normal.change_to(|_| Err("full"), |_| applied = true);
        assert_eq!(result, Err("full"));
        assert!(!applied);
    }

    #[test]
    fn test_no_remote_mode_blocks_home_apps() {
        assert!(OperatingMode::Normal.remote_allowed());
        assert!(!OperatingMode::NoRemoteLockUnlock.remote_allowed());
        assert_eq!(OperatingMode::default(), OperatingMode::Normal);
    }
}
