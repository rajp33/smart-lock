//! What an accepted phone can ask for, and what the lock answers.
//!
//! Both are JSON objects inside encrypted messages. Requests are named by
//! `cmd` and answers by `result`.

use alloc::string::String;
use alloc::vec::Vec;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::handshake::Platform;
use super::passkey::Assertion;
use super::phones::{Phone, Refusal, Role};
use crate::controller::LockStatus;
use crate::permission::{DenyReason, PhoneId};

/// Longest request in bytes, before encryption.
pub const MAX_REQUEST_LEN: usize = 1_536;

/// Bytes, written in JSON as URL-safe base64 without padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bytes(pub Vec<u8>);

impl Serialize for Bytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&URL_SAFE_NO_PAD.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = alloc::borrow::Cow::<'de, str>::deserialize(deserializer)?;
        URL_SAFE_NO_PAD
            .decode(text.as_bytes())
            .map(Self)
            .map_err(|_| serde::de::Error::custom("not base64"))
    }
}

impl Bytes {
    /// Read a phone id.
    pub fn phone_id(&self) -> Option<PhoneId> {
        self.0.as_slice().try_into().ok().map(PhoneId)
    }
}

impl From<PhoneId> for Bytes {
    fn from(id: PhoneId) -> Self {
        Self(id.0.to_vec())
    }
}

/// The browser's answer to a [`Request::Challenge`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    /// `authenticatorData`.
    pub auth: Bytes,
    /// `clientDataJSON`.
    pub client: Bytes,
    /// `signature`.
    pub sig: Bytes,
}

impl From<Check> for Assertion {
    fn from(check: Check) -> Self {
        Self {
            authenticator_data: check.auth.0,
            client_data: check.client.0,
            signature: check.sig.0,
        }
    }
}

/// A request from an accepted phone.
///
/// `check` is needed only if the phone's Touch ID or Face ID setting is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", deny_unknown_fields)]
pub enum Request {
    /// Lock, position and role.
    GetStatus,
    /// Lock the door.
    Lock,
    /// Get a token for one unlock.
    Token {
        /// Touch ID or Face ID.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        check: Option<Check>,
    },
    /// Unlock the door with a fresh token.
    Unlock {
        /// From [`Reply::Token`].
        token: Bytes,
    },
    /// Get a challenge for Touch ID or Face ID.
    Challenge,
    /// Turn Touch ID or Face ID on for this phone, with a first check.
    SetPasskey {
        /// The passkey's P-256 public key.
        key: Bytes,
        /// The website's relying party id.
        site: String,
        /// The website's address.
        origin: String,
        /// An answer made with the new passkey.
        check: Check,
    },
    /// Turn it off again.
    ClearPasskey {
        /// Touch ID or Face ID.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        check: Option<Check>,
    },
    /// Owner: list the enrolled phones.
    Phones,
    /// Owner: make a one-time invite.
    Invite {
        /// The role it gives.
        role: Role,
        /// Touch ID or Face ID.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        check: Option<Check>,
    },
    /// Owner: change a phone's name.
    Rename {
        /// The phone.
        id: Bytes,
        /// Its new name.
        name: String,
    },
    /// Owner: remove a phone.
    Remove {
        /// The phone.
        id: Bytes,
        /// Touch ID or Face ID.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        check: Option<Check>,
    },
    /// Owner: replace the setup code.
    NewSetupCode {
        /// Touch ID or Face ID.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        check: Option<Check>,
    },
    /// Owner: read the logs.
    GetLogs,
}

impl Request {
    /// Read a request. `None` if it is not exactly one known request.
    pub fn from_json(json: &[u8]) -> Option<Self> {
        if json.len() > MAX_REQUEST_LEN {
            return None;
        }
        serde_json::from_slice(json).ok()
    }

    /// Write a request, as the phone does.
    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// The lowest role that may ask for this.
    pub const fn needed_role(&self) -> Role {
        match self {
            Request::GetStatus
            | Request::Lock
            | Request::Token { .. }
            | Request::Unlock { .. }
            | Request::Challenge
            | Request::SetPasskey { .. }
            | Request::ClearPasskey { .. } => Role::Member,
            Request::Phones
            | Request::Invite { .. }
            | Request::Rename { .. }
            | Request::Remove { .. }
            | Request::NewSetupCode { .. }
            | Request::GetLogs => Role::Owner,
        }
    }

    /// Whether this needs Touch ID or Face ID on a phone that has it on, and
    /// the check it came with.
    pub(super) fn take_check(&mut self) -> Option<Option<Check>> {
        match self {
            Request::Token { check }
            | Request::ClearPasskey { check }
            | Request::Invite { check, .. }
            | Request::Remove { check, .. }
            | Request::NewSetupCode { check } => Some(check.take()),
            Request::GetStatus
            | Request::Lock
            // The token already needed a check.
            | Request::Unlock { .. }
            | Request::Challenge
            // Checked against the new passkey instead.
            | Request::SetPasskey { .. }
            | Request::Phones
            | Request::Rename { .. }
            | Request::GetLogs => None,
        }
    }
}

/// Why a request was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The request could not be understood.
    Invalid,
    /// Only owners may do that.
    OwnersOnly,
    /// Touch ID or Face ID is needed first.
    CheckNeeded,
    /// Touch ID or Face ID did not succeed.
    CheckFailed,
    /// The token is wrong, used or too old.
    BadToken,
    /// This phone is no longer enrolled.
    NotEnrolled,
    /// The lock is moving.
    Busy,
    /// The motor is not available.
    NoServo,
    /// The lock is being reset.
    Resetting,
    /// The lock refused for another reason.
    Refused,
    /// All places for phones are taken.
    Full,
    /// The lock needs at least one owner.
    LastOwner,
    /// There is no such phone.
    NotFound,
    /// The name can't be used.
    BadName,
    /// It could not be saved.
    Storage,
}

impl From<Refusal> for ErrorCode {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::NotOpen => ErrorCode::Refused,
            Refusal::Full => ErrorCode::Full,
            Refusal::LastOwner => ErrorCode::LastOwner,
            Refusal::NotFound => ErrorCode::NotFound,
            Refusal::BadName => ErrorCode::BadName,
            Refusal::Storage => ErrorCode::Storage,
        }
    }
}

impl From<DenyReason> for ErrorCode {
    fn from(reason: DenyReason) -> Self {
        match reason {
            DenyReason::NotProven | DenyReason::RemoteOff => ErrorCode::Refused,
            DenyReason::NotEnrolled => ErrorCode::NotEnrolled,
            DenyReason::Expired => ErrorCode::BadToken,
            DenyReason::Resetting => ErrorCode::Resetting,
            DenyReason::Busy => ErrorCode::Busy,
            DenyReason::NoServo => ErrorCode::NoServo,
        }
    }
}

/// A phone as shown to owners.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PhoneInfo {
    /// The phone's id.
    pub id: Bytes,
    /// Its name.
    pub name: String,
    /// What it may do.
    pub role: Role,
    /// What kind of device it is.
    pub platform: Platform,
    /// Whether it needs Touch ID or Face ID.
    pub passkey: bool,
}

impl From<&Phone> for PhoneInfo {
    fn from(phone: &Phone) -> Self {
        Self {
            id: phone.id.into(),
            name: phone.name.clone(),
            role: phone.role,
            platform: phone.platform,
            passkey: phone.passkey.is_some(),
        }
    }
}

/// The lock's position in the words the website uses.
const fn position(status: LockStatus) -> &'static str {
    match status {
        LockStatus::Unknown => "unknown",
        LockStatus::Locked => "locked",
        LockStatus::Unlocked => "unlocked",
        LockStatus::NotFullyLocked => "not_fully_locked",
    }
}

fn serialize_position<S: Serializer>(
    status: &LockStatus,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(position(*status))
}

/// An answer, or news the phone didn't ask for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Reply {
    /// Done. For lock and unlock, the movement has started; the next status
    /// says how it ended.
    Ok,
    /// Refused.
    Error {
        /// Why.
        code: ErrorCode,
    },
    /// Where the lock is, and what this phone may do. Also sent on its own
    /// when the lock moves.
    Status {
        /// The position.
        #[serde(serialize_with = "serialize_position")]
        lock: LockStatus,
        /// The last movement was not confirmed.
        jammed: bool,
        /// Whether switches measure the position. Otherwise it is only assumed.
        measured: bool,
        /// This phone's role.
        role: Role,
        /// Whether this phone needs Touch ID or Face ID.
        passkey: bool,
        /// False on a development lock, whose stored keys anyone could read.
        keys_protected: bool,
        /// Phones added with the setup code since this owner last connected.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        new_phones: Vec<PhoneInfo>,
    },
    /// Permission for one unlock within 3 seconds.
    Token {
        /// To send back with [`Request::Unlock`].
        token: Bytes,
    },
    /// Something for the passkey to sign within 30 seconds.
    Challenge {
        /// The challenge.
        challenge: Bytes,
    },
    /// All enrolled phones.
    Phones {
        /// The phones.
        phones: Vec<PhoneInfo>,
    },
    /// Text for a QR code: an invite or a new setup code.
    Code {
        /// The text.
        code: String,
    },
    /// Recent log lines, oldest first.
    Logs {
        /// The lines.
        lines: Vec<String>,
    },
}

impl Reply {
    /// Write an answer.
    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_requests_read_as_documented() {
        for (json, expected) in [
            (r#"{"cmd":"GetStatus"}"#, Request::GetStatus),
            (r#"{"cmd":"Lock"}"#, Request::Lock),
            (r#"{"cmd":"Token"}"#, Request::Token { check: None }),
            (
                r#"{"cmd":"Unlock","token":"AQID"}"#,
                Request::Unlock {
                    token: Bytes(vec![1, 2, 3]),
                },
            ),
            (
                r#"{"cmd":"Rename","id":"AQIDBAUGBwg","name":"Raj\u0027s \"Mac\""}"#,
                Request::Rename {
                    id: PhoneId([1, 2, 3, 4, 5, 6, 7, 8]).into(),
                    name: "Raj's \"Mac\"".into(),
                },
            ),
        ] {
            assert_eq!(Request::from_json(json.as_bytes()), Some(expected.clone()));
            assert_eq!(Request::from_json(&expected.to_json()), Some(expected));
        }
    }

    #[test]
    fn test_anything_else_is_refused() {
        for json in [
            "",
            "{}",
            r#"{"cmd":"Open"}"#,
            r#"{"cmd":"Unlock"}"#,
            r#"{"cmd":"Unlock","token":"AQID","force":true}"#,
            r#"{"cmd":"Lock"} {"cmd":"Unlock","token":"AQID"}"#,
            r#"{"cmd":"Invite","role":"admin"}"#,
        ] {
            assert_eq!(Request::from_json(json.as_bytes()), None, "{json}");
        }
        let long = format!(r#"{{"cmd":"Lock"{}}}"#, " ".repeat(MAX_REQUEST_LEN));
        assert_eq!(Request::from_json(long.as_bytes()), None);
    }

    #[test]
    fn test_answers_are_written_as_documented() {
        let status = Reply::Status {
            lock: LockStatus::Locked,
            jammed: false,
            measured: true,
            role: Role::Member,
            passkey: false,
            keys_protected: false,
            new_phones: Vec::new(),
        };
        assert_eq!(
            status.to_json(),
            br#"{"result":"status","lock":"locked","jammed":false,"measured":true,"role":"member","passkey":false,"keys_protected":false}"#
        );
        let error = Reply::Error {
            code: ErrorCode::LastOwner,
        };
        assert_eq!(
            error.to_json(),
            br#"{"result":"error","code":"last_owner"}"#
        );
    }

    proptest! {
        #[test]
        fn test_random_requests_never_panic(json in proptest::collection::vec(any::<u8>(), 0..200)) {
            let _ = Request::from_json(&json);
        }
    }
}
