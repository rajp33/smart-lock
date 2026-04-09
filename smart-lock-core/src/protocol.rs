//! Command protocol types for the smart lock system.
//!
//! This module defines the command and response types used for communication
//! between the firmware and companion apps over BLE/HTTP. These types are
//! defined now for Phase 1 preparation but will be fully implemented in Phase 2.

use crate::component::ComponentStatus;
use crate::lock_state::LockState;

/// Commands that can be sent to the smart lock device.
///
/// This enum will be extended as new capabilities are added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Command {
    /// Request the current device status (components + lock state)
    GetStatus,

    // Future commands (Phase 2+):
    // SetLockState { locked: bool },
    // SetLedColor { r: u8, g: u8, b: u8 },
    // ServoSetAngle { angle: u8 },
    // StartPairing,
    // FactoryReset,
}

/// Error codes for failed operations
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum ErrorCode {
    /// The requested command is not implemented
    NotImplemented,
    /// The requested component is not available
    ComponentUnavailable,
    /// Invalid parameter value
    InvalidParameter,
    /// Operation failed due to internal error
    InternalError,
    /// Operation not permitted in current state
    NotPermitted,
}

/// Responses sent back to the client after processing a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Response {
    /// Status response containing component and lock state information
    Status {
        /// Current status of all detected components
        components: ComponentStatus,
        /// Current state of the lock mechanism
        lock_state: LockState,
    },
    /// Operation completed successfully
    Ok,
    /// Operation failed with error code
    Error(ErrorCode),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_command_get_status() {
        let cmd = Command::GetStatus;
        assert_eq!(cmd, Command::GetStatus);
    }

    #[test]
    fn test_error_code_variants() {
        let errors = [
            ErrorCode::NotImplemented,
            ErrorCode::ComponentUnavailable,
            ErrorCode::InvalidParameter,
            ErrorCode::InternalError,
            ErrorCode::NotPermitted,
        ];

        // Ensure all variants are distinct
        for (i, e1) in errors.iter().enumerate() {
            for (j, e2) in errors.iter().enumerate() {
                if i == j {
                    assert_eq!(e1, e2);
                } else {
                    assert_ne!(e1, e2);
                }
            }
        }
    }

    #[test]
    fn test_response_status_construction() {
        let response = Response::Status {
            components: ComponentStatus::default(),
            lock_state: LockState::Locked,
        };

        if let Response::Status {
            components,
            lock_state,
        } = response
        {
            assert!(!components.button);
            assert_eq!(lock_state, LockState::Locked);
        } else {
            panic!("Expected Response::Status");
        }
    }

    #[test]
    fn test_response_ok() {
        let response = Response::Ok;
        assert_eq!(response, Response::Ok);
    }

    #[test]
    fn test_response_error() {
        let response = Response::Error(ErrorCode::NotImplemented);
        if let Response::Error(code) = response {
            assert_eq!(code, ErrorCode::NotImplemented);
        } else {
            panic!("Expected Response::Error");
        }
    }
}
