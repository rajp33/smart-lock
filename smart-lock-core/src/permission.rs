//! The one permission check that every lock and unlock request passes.
//!
//! Each source proves identity in its own way first. This check then decides
//! whether the lock may move now.

/// Oldest a request may be when it is decided.
pub const MAX_REQUEST_AGE_MS: u64 = 3_000;

/// What a request asks the lock to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Action {
    /// Move to locked.
    Lock,
    /// Move to unlocked.
    Unlock,
}

/// The id of an enrolled phone: the start of the SHA-256 of its public keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct PhoneId(pub [u8; 8]);

/// Who is asking, as proved by the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Requester {
    /// The inside button. Reaching it requires being indoors.
    Button,
    /// A home paired over Matter, and the device in it that sent the command.
    MatterHome {
        /// The lock's local number for the home.
        fabric: u8,
        /// The sending device's id in that home.
        node: u64,
    },
    /// A Matter pairing session, which has full rights before any home is added.
    MatterPairing,
    /// A phone in an accepted Bluetooth session.
    Phone(PhoneId),
    /// The development Bluetooth service, which has no authentication.
    OpenBluetooth,
}

/// A request to move the lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Request {
    /// Who is asking.
    pub requester: Requester,
    /// What they ask for.
    pub action: Action,
    /// When the request began. This is arrival, unless the source can prove an
    /// earlier start, such as when the lock issued a one-use token.
    pub started_ms: u64,
}

/// Why a request was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum DenyReason {
    /// The source has not proved who is asking.
    NotProven,
    /// The phone or home is no longer enrolled.
    NotEnrolled,
    /// The request is too old, or its start time makes no sense.
    Expired,
    /// The lock is erasing its pairings.
    Resetting,
    /// A home app has turned off remote operation.
    RemoteOff,
    /// The lock is already moving.
    Busy,
    /// The servo is not available.
    NoServo,
}

/// Looks up whether a phone or home is still enrolled.
///
/// The check asks at decision time, so a phone or home that was removed is
/// refused even over a connection that is still open.
pub trait Enrollment {
    /// Whether `requester` may still use the lock.
    fn is_enrolled(&self, requester: Requester) -> bool;
}

/// The lock's own state that the check depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Conditions {
    /// The current time.
    pub now_ms: u64,
    /// The lock is moving.
    pub moving: bool,
    /// The lock is erasing its pairings.
    pub resetting: bool,
    /// Home apps may lock and unlock.
    pub remote_allowed: bool,
    /// The servo is available.
    pub servo_ready: bool,
    /// This is a development build with the open Bluetooth service.
    pub open_bluetooth: bool,
}

/// Decide whether `request` may move the lock now.
///
/// Identity is checked first, so an unproven source learns nothing about the
/// lock from the reason it is given.
pub fn check(
    request: &Request,
    conditions: &Conditions,
    enrollment: &impl Enrollment,
) -> Result<(), DenyReason> {
    let is_home_app = match request.requester {
        Requester::Button => false,
        Requester::MatterHome { .. } => {
            if !enrollment.is_enrolled(request.requester) {
                return Err(DenyReason::NotEnrolled);
            }
            true
        }
        Requester::MatterPairing => return Err(DenyReason::NotProven),
        Requester::Phone(_) => {
            if !enrollment.is_enrolled(request.requester) {
                return Err(DenyReason::NotEnrolled);
            }
            false
        }
        Requester::OpenBluetooth => {
            if !conditions.open_bluetooth {
                return Err(DenyReason::NotProven);
            }
            false
        }
    };

    match conditions.now_ms.checked_sub(request.started_ms) {
        Some(age_ms) if age_ms <= MAX_REQUEST_AGE_MS => {}
        Some(_) | None => return Err(DenyReason::Expired),
    }
    if conditions.resetting {
        return Err(DenyReason::Resetting);
    }
    if is_home_app && !conditions.remote_allowed {
        return Err(DenyReason::RemoteOff);
    }
    if conditions.moving {
        return Err(DenyReason::Busy);
    }
    if !conditions.servo_ready {
        return Err(DenyReason::NoServo);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Homes(&'static [u8]);

    impl Enrollment for Homes {
        fn is_enrolled(&self, requester: Requester) -> bool {
            match requester {
                Requester::MatterHome { fabric, .. } => self.0.contains(&fabric),
                Requester::Phone(id) => id == PHONE,
                Requester::Button | Requester::MatterPairing | Requester::OpenBluetooth => false,
            }
        }
    }

    const PHONE: PhoneId = PhoneId([1; 8]);
    const HOME: Requester = Requester::MatterHome { fabric: 1, node: 7 };
    const READY: Conditions = Conditions {
        now_ms: 10_000,
        moving: false,
        resetting: false,
        remote_allowed: true,
        servo_ready: true,
        open_bluetooth: false,
    };

    fn ask(requester: Requester, conditions: Conditions) -> Result<(), DenyReason> {
        let request = Request {
            requester,
            action: Action::Unlock,
            started_ms: 10_000,
        };
        check(&request, &conditions, &Homes(&[1]))
    }

    #[test]
    fn test_paired_home_and_button_are_allowed() {
        assert_eq!(ask(HOME, READY), Ok(()));
        assert_eq!(ask(Requester::Button, READY), Ok(()));
    }

    #[test]
    fn test_pairing_session_is_denied() {
        assert_eq!(
            ask(Requester::MatterPairing, READY),
            Err(DenyReason::NotProven)
        );
    }

    #[test]
    fn test_removed_home_is_denied() {
        let removed = Requester::MatterHome { fabric: 2, node: 7 };
        assert_eq!(ask(removed, READY), Err(DenyReason::NotEnrolled));
    }

    #[test]
    fn test_enrolled_phone_is_allowed_and_removed_phone_denied() {
        assert_eq!(ask(Requester::Phone(PHONE), READY), Ok(()));
        let removed = Requester::Phone(PhoneId([2; 8]));
        assert_eq!(ask(removed, READY), Err(DenyReason::NotEnrolled));
    }

    #[test]
    fn test_open_bluetooth_needs_a_development_build() {
        assert_eq!(
            ask(Requester::OpenBluetooth, READY),
            Err(DenyReason::NotProven)
        );
        let development = Conditions {
            open_bluetooth: true,
            ..READY
        };
        assert_eq!(ask(Requester::OpenBluetooth, development), Ok(()));
    }

    #[test]
    fn test_age_limit() {
        for (started_ms, expected) in [
            (7_000, Ok(())),
            (6_999, Err(DenyReason::Expired)),
            // A start in the future can't be trusted.
            (10_001, Err(DenyReason::Expired)),
        ] {
            let request = Request {
                requester: HOME,
                action: Action::Unlock,
                started_ms,
            };
            assert_eq!(check(&request, &READY, &Homes(&[1])), expected);
        }
    }

    #[test]
    fn test_busy_reset_and_missing_servo_are_denied() {
        let moving = Conditions {
            moving: true,
            ..READY
        };
        let resetting = Conditions {
            resetting: true,
            ..READY
        };
        let no_servo = Conditions {
            servo_ready: false,
            ..READY
        };
        for requester in [HOME, Requester::Button] {
            assert_eq!(ask(requester, moving), Err(DenyReason::Busy));
            assert_eq!(ask(requester, resetting), Err(DenyReason::Resetting));
            assert_eq!(ask(requester, no_servo), Err(DenyReason::NoServo));
        }
    }

    #[test]
    fn test_remote_off_blocks_home_apps_only() {
        let remote_off = Conditions {
            remote_allowed: false,
            open_bluetooth: true,
            ..READY
        };
        assert_eq!(ask(HOME, remote_off), Err(DenyReason::RemoteOff));
        assert_eq!(ask(Requester::Button, remote_off), Ok(()));
        assert_eq!(ask(Requester::OpenBluetooth, remote_off), Ok(()));
        assert_eq!(ask(Requester::Phone(PHONE), remote_off), Ok(()));
    }

    #[test]
    fn test_unproven_source_learns_nothing_about_the_lock() {
        let everything_wrong = Conditions {
            moving: true,
            resetting: true,
            remote_allowed: false,
            servo_ready: false,
            ..READY
        };
        assert_eq!(
            ask(Requester::MatterPairing, everything_wrong),
            Err(DenyReason::NotProven)
        );
    }
}
