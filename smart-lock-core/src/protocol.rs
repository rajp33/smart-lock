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
    Lock,
    Unlock,
    SetLedColor {
        r: u8,
        g: u8,
        b: u8,
    },
    // Future commands (Phase 2+):
    // SetLockState { locked: bool },
    // SetLedColor { r: u8, g: u8, b: u8 },
    // ServoSetAngle { angle: u8 },
    // StartPairing,
    // FactoryReset,
}

/// Error codes for failed operations
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "protocol", derive(serde::Serialize, serde::Deserialize))]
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
#[cfg_attr(feature = "protocol", derive(serde::Serialize))]
#[cfg_attr(feature = "protocol", serde(tag = "result", rename_all = "lowercase"))]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Response {
    /// Status response containing component and lock state information
    Status {
        /// Current status of all detected components
        components: ComponentStatus,
        /// Current state of the lock mechanism
        lock_state: LockState,
    },
    /// The operation was accepted. Actuator completion is reported through a
    /// subsequent status read or notification.
    Ok,
    /// Operation failed with error code
    Error { code: ErrorCode },
}

pub const MAX_JSON_LEN: usize = 256;
pub const ATT_PAYLOAD_LEN: usize = 20;
#[cfg(feature = "protocol")]
pub type Json = heapless::String<MAX_JSON_LEN>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolError {
    /// Input was not exactly one supported command object.
    Malformed,
    /// Input exceeded [`MAX_JSON_LEN`].
    Oversize,
    /// A response could not fit in the bounded output buffer.
    Encode,
}

#[cfg(feature = "protocol")]
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CommandWire<'a> {
    #[serde(borrow)]
    cmd: &'a str,
    r: Option<u8>,
    g: Option<u8>,
    b: Option<u8>,
}

#[cfg(feature = "protocol")]
pub fn decode_command(input: &[u8]) -> Result<Command, ProtocolError> {
    if input.is_empty() {
        return Err(ProtocolError::Malformed);
    }
    if input.len() > MAX_JSON_LEN {
        return Err(ProtocolError::Oversize);
    }
    let (wire, used) = serde_json_core::from_slice::<CommandWire<'_>>(input)
        .map_err(|_| ProtocolError::Malformed)?;
    if !input[used..].iter().all(u8::is_ascii_whitespace) {
        return Err(ProtocolError::Malformed);
    }

    match (wire.cmd, wire.r, wire.g, wire.b) {
        ("GetStatus", None, None, None) => Ok(Command::GetStatus),
        ("Lock", None, None, None) => Ok(Command::Lock),
        ("Unlock", None, None, None) => Ok(Command::Unlock),
        ("SetLedColor", Some(r), Some(g), Some(b)) => Ok(Command::SetLedColor { r, g, b }),
        _ => Err(ProtocolError::Malformed),
    }
}

#[cfg(feature = "protocol")]
pub fn encode_response(response: &Response) -> Result<Json, ProtocolError> {
    serde_json_core::to_string::<_, MAX_JSON_LEN>(response).map_err(|_| ProtocolError::Encode)
}

pub const fn notification_chunks(encoded_len: usize, att_payload_len: usize) -> usize {
    if encoded_len == 0 || att_payload_len == 0 {
        0
    } else {
        encoded_len.div_ceil(att_payload_len)
    }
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
        let response = Response::Error {
            code: ErrorCode::NotImplemented,
        };
        if let Response::Error { code } = response {
            assert_eq!(code, ErrorCode::NotImplemented);
        } else {
            panic!("Expected Response::Error");
        }
    }

    #[cfg(feature = "protocol")]
    #[test]
    fn json_commands_are_strict_and_bounded() {
        assert_eq!(
            decode_command(br#"{"cmd":"GetStatus"}"#),
            Ok(Command::GetStatus)
        );
        assert_eq!(decode_command(br#"{"cmd":"Lock"}"#), Ok(Command::Lock));
        assert_eq!(decode_command(br#"{"cmd":"Unlock"}"#), Ok(Command::Unlock));
        assert_eq!(
            decode_command(br#"{"cmd":"SetLedColor","r":1,"g":2,"b":3}"#),
            Ok(Command::SetLedColor { r: 1, g: 2, b: 3 })
        );
        assert_eq!(decode_command(b"{}"), Err(ProtocolError::Malformed));
        assert_eq!(
            decode_command(br#"{"cmd":"Lock","cmd":"Unlock"}"#),
            Err(ProtocolError::Malformed)
        );
        assert_eq!(
            decode_command(br#"{"cmd":"Lock","extra":1}"#),
            Err(ProtocolError::Malformed)
        );
        assert_eq!(
            decode_command(br#"{"cmd":"Lock","r":1}"#),
            Err(ProtocolError::Malformed)
        );
        assert_eq!(
            decode_command(br#"{"cmd":"SetLedColor","r":1,"g":2}"#),
            Err(ProtocolError::Malformed)
        );
        assert_eq!(
            decode_command(br#"{"cmd":"SetLedColor","r":256,"g":2,"b":3}"#),
            Err(ProtocolError::Malformed)
        );
        assert_eq!(
            decode_command(br#"{"cmd":"Lock"}junk"#),
            Err(ProtocolError::Malformed)
        );
        assert_eq!(
            decode_command(b" \t{\"cmd\":\"Lock\"}\r\n"),
            Ok(Command::Lock)
        );
        assert_eq!(
            decode_command(&[b'x'; MAX_JSON_LEN + 1]),
            Err(ProtocolError::Oversize)
        );
    }

    #[cfg(feature = "protocol")]
    #[test]
    fn response_wire_format_and_mtu_chunking() {
        assert_eq!(
            encode_response(&Response::Ok).unwrap().as_str(),
            r#"{"result":"ok"}"#
        );
        assert_eq!(
            encode_response(&Response::Error {
                code: ErrorCode::ComponentUnavailable
            })
            .unwrap()
            .as_str(),
            r#"{"result":"error","code":"ComponentUnavailable"}"#
        );
        assert_eq!(notification_chunks(0, ATT_PAYLOAD_LEN), 0);
        assert_eq!(notification_chunks(20, ATT_PAYLOAD_LEN), 1);
        assert_eq!(notification_chunks(21, ATT_PAYLOAD_LEN), 2);
    }
}
