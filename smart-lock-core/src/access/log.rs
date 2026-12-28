//! What the lock did, in words, for owners.

use alloc::format;
use alloc::string::String;

use super::phones::Access;
use super::storage::RecordStore;
use crate::controller::{Cause, LockEvent, Record};
use crate::permission::{Action, DenyReason, Requester};

const fn done(action: Action) -> &'static str {
    match action {
        Action::Lock => "Locked",
        Action::Unlock => "Unlocked",
    }
}

const fn wanted(action: Action) -> &'static str {
    match action {
        Action::Lock => "lock",
        Action::Unlock => "unlock",
    }
}

const fn why(reason: DenyReason) -> &'static str {
    match reason {
        DenyReason::NotProven => "not proven",
        DenyReason::NotEnrolled => "not enrolled",
        DenyReason::Expired => "too late",
        DenyReason::Resetting => "resetting",
        DenyReason::RemoteOff => "home apps are turned off",
        DenyReason::Busy => "already moving",
        DenyReason::NoServo => "no motor",
    }
}

fn who<S: RecordStore>(requester: Requester, access: &Access<S>) -> String {
    match requester {
        Requester::Button => "the button".into(),
        Requester::MatterHome { .. } | Requester::MatterPairing => "a home app".into(),
        Requester::Phone(id) => match access.phone(id) {
            Some(phone) => phone.name.clone(),
            None => "a removed phone".into(),
        },
    }
}

/// Describe a record, such as `65 s ago: Unlocked by Kitchen Mac`.
///
/// The lock has no clock, so it can only say how long ago something was.
pub fn describe<S: RecordStore>(record: &Record, access: &Access<S>, now_ms: u64) -> String {
    let ago = now_ms.saturating_sub(record.at_ms) / 1_000;
    let event = match record.event {
        LockEvent::Operated {
            action,
            cause: Cause::Requested(requester),
        } => format!("{} by {}", done(action), who(requester, access)),
        LockEvent::Operated {
            action,
            cause: Cause::Manual,
        } => format!("{} by hand", done(action)),
        LockEvent::Jammed { action, requester } => format!(
            "Could not {}, asked by {}",
            wanted(action),
            who(requester, access)
        ),
        LockEvent::Denied {
            action,
            requester,
            reason,
        } => format!(
            "Refused to {} for {}: {}",
            wanted(action),
            who(requester, access),
            why(reason)
        ),
    };
    format!("{ago} s ago: {event}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::storage::StorageKey;
    use crate::access::testing::{self, TestRng, TestStore};
    use crate::permission::PhoneId;

    #[test]
    fn test_events_are_described_in_words() {
        let access = testing::load(
            TestStore::default(),
            StorageKey::DEVELOPMENT,
            &mut TestRng::default(),
        )
        .unwrap();
        let text = |event| {
            describe(
                &Record {
                    at_ms: 5_000,
                    event,
                },
                &access,
                70_500,
            )
        };
        assert_eq!(
            text(LockEvent::Operated {
                action: Action::Unlock,
                cause: Cause::Manual
            }),
            "65 s ago: Unlocked by hand"
        );
        assert_eq!(
            text(LockEvent::Denied {
                action: Action::Unlock,
                requester: Requester::Phone(PhoneId([1; 8])),
                reason: DenyReason::NotEnrolled,
            }),
            "65 s ago: Refused to unlock for a removed phone: not enrolled"
        );
    }
}
