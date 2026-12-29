//! The lock controller: the only code that may start a movement.
//!
//! The controller has no hardware access. Firmware feeds it requests, switch
//! positions and the time, and does what the returned values say.

use crate::lock_state::LockState;
use crate::permission::{self, Action, Conditions, DenyReason, Enrollment, Request, Requester};
use crate::position::Position;

/// How long a movement has to be confirmed by the switches.
pub const CONFIRM_TIMEOUT_MS: u64 = 2_000;

/// How long a bench build waits before it assumes a movement finished.
pub const ASSUMED_MOVE_MS: u64 = 500;

/// Number of past results kept in memory.
pub const HISTORY_LEN: usize = 16;

/// How the controller learns where the lock is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Sensing {
    /// From the thumb-turn switches.
    Switches,
    /// Assumed from finished movements. For the bench only, never on a door.
    Assumed,
}

/// What phones are told about the lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct LockReport {
    /// The state, as in [`LockController::status`].
    pub status: LockStatus,
    /// The last movement was not confirmed.
    pub jammed: bool,
    /// Whether switches measure the position. Otherwise it is only assumed.
    pub measured: bool,
}

/// What caused a change of position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Cause {
    /// An allowed request.
    Requested(Requester),
    /// The key or thumb turn, by hand.
    Manual,
}

/// Something worth recording and reporting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum LockEvent {
    /// The lock reached one of its two ends.
    Operated {
        /// Locked or unlocked.
        action: Action,
        /// Who or what did it.
        cause: Cause,
    },
    /// A movement was not confirmed in time. The servo must stop.
    Jammed {
        /// What the movement was meant to do.
        action: Action,
        /// Who asked for it.
        requester: Requester,
    },
    /// A request was refused.
    Denied {
        /// What was asked.
        action: Action,
        /// Who asked.
        requester: Requester,
        /// Why it was refused.
        reason: DenyReason,
    },
}

/// A recorded event and when it happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Record {
    /// Milliseconds since start-up.
    pub at_ms: u64,
    /// What happened.
    pub event: LockEvent,
}

/// Result of an allowed request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Accepted {
    /// Drive the servo to this target now.
    Move(Action),
    /// The lock is already there. Don't drive the servo.
    AlreadyThere,
    /// The lock is already on its way there. Don't drive the servo again.
    AlreadyMoving,
}

/// What the lock reports to home apps and the companion app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum LockStatus {
    /// The position can't be known.
    Unknown,
    /// Confirmed locked.
    Locked,
    /// Confirmed unlocked.
    Unlocked,
    /// Moving, or stopped between the two ends.
    NotFullyLocked,
}

#[derive(Debug, Clone, Copy)]
struct Movement {
    action: Action,
    requester: Requester,
    deadline_ms: u64,
}

/// Decides when the lock moves and tracks where it is.
#[derive(Debug)]
pub struct LockController {
    sensing: Sensing,
    servo_ready: bool,
    remote_allowed: bool,
    resetting: bool,
    jammed: bool,
    position: Position,
    movement: Option<Movement>,
    history: [Option<Record>; HISTORY_LEN],
    next_record: usize,
}

impl LockController {
    /// Create a controller. It never asks for a movement by itself.
    pub const fn new(sensing: Sensing) -> Self {
        Self {
            sensing,
            servo_ready: false,
            remote_allowed: true,
            resetting: false,
            jammed: false,
            position: Position::Unknown,
            movement: None,
            history: [None; HISTORY_LEN],
            next_record: 0,
        }
    }

    /// Record that the servo can be driven.
    pub fn set_servo_ready(&mut self) {
        self.servo_ready = true;
    }

    /// Allow or refuse lock and unlock from home apps.
    pub fn set_remote_allowed(&mut self, allowed: bool) {
        self.remote_allowed = allowed;
    }

    /// Whether home apps may lock and unlock.
    pub const fn remote_allowed(&self) -> bool {
        self.remote_allowed
    }

    /// Refuse all requests from now on, because the pairings are being erased.
    ///
    /// A movement that has already started runs to its end. The lock restarts
    /// after a reset, so there is no way back.
    pub fn begin_reset(&mut self) {
        self.resetting = true;
    }

    /// Ask to move the lock.
    ///
    /// Drive the servo only when this returns [`Accepted::Move`].
    pub fn request(
        &mut self,
        request: Request,
        now_ms: u64,
        enrollment: &impl Enrollment,
    ) -> Result<Accepted, DenyReason> {
        // Apple Home repeats a command while it runs. A repeat asks for nothing
        // new, so it isn't a conflict, but it still has to pass every other check.
        let repeat = self
            .movement
            .is_some_and(|movement| movement.action == request.action);
        let conditions = Conditions {
            now_ms,
            moving: self.is_moving() && !repeat,
            resetting: self.resetting,
            remote_allowed: self.remote_allowed,
            servo_ready: self.servo_ready,
        };
        let Request {
            requester, action, ..
        } = request;

        if let Err(reason) = permission::check(&request, &conditions, enrollment) {
            self.record(
                now_ms,
                LockEvent::Denied {
                    action,
                    requester,
                    reason,
                },
            );
            return Err(reason);
        }
        if repeat {
            return Ok(Accepted::AlreadyMoving);
        }
        if self.position == target(action) {
            return Ok(Accepted::AlreadyThere);
        }

        let allowance_ms = match self.sensing {
            Sensing::Switches => CONFIRM_TIMEOUT_MS,
            Sensing::Assumed => ASSUMED_MOVE_MS,
        };
        self.movement = Some(Movement {
            action,
            requester,
            deadline_ms: now_ms.saturating_add(allowance_ms),
        });
        Ok(Accepted::Move(action))
    }

    /// Take in the steady position from the switches.
    ///
    /// Returns an event when the lock reached one of its ends. Ignored in a
    /// bench build, which has no switches.
    pub fn position_changed(&mut self, position: Position, now_ms: u64) -> Option<LockEvent> {
        if self.sensing == Sensing::Assumed || position == self.position {
            return None;
        }
        let previous = self.position;
        self.position = position;
        if position.is_settled() {
            self.jammed = false;
        }

        let action = match position {
            Position::Locked => Action::Lock,
            Position::Unlocked => Action::Unlock,
            Position::Between | Position::Unknown => return None,
        };
        if let Some(movement) = self.movement {
            // The opposite end is not the end of this movement.
            return if movement.action == action {
                Some(self.finish(movement, now_ms))
            } else {
                None
            };
        }
        // The first reading after start-up shows where the lock is. Nobody moved it.
        if previous == Position::Unknown {
            return None;
        }
        Some(self.record(
            now_ms,
            LockEvent::Operated {
                action,
                cause: Cause::Manual,
            },
        ))
    }

    /// Let time pass. Call this often while the lock is moving.
    ///
    /// On [`LockEvent::Jammed`], stop driving the servo.
    pub fn tick(&mut self, now_ms: u64) -> Option<LockEvent> {
        let movement = self.movement?;
        if now_ms < movement.deadline_ms {
            return None;
        }
        match self.sensing {
            Sensing::Assumed => {
                self.position = target(movement.action);
                Some(self.finish(movement, now_ms))
            }
            Sensing::Switches => {
                self.movement = None;
                self.jammed = true;
                Some(self.record(
                    now_ms,
                    LockEvent::Jammed {
                        action: movement.action,
                        requester: movement.requester,
                    },
                ))
            }
        }
    }

    /// Report time during which nobody could look at the switches, such as
    /// when a long calculation held the processor.
    ///
    /// It doesn't count toward the time limit of a movement, so a lock that
    /// arrived in the meantime isn't taken for a jam.
    pub fn add_unwatched_time(&mut self, unwatched_ms: u64) {
        if let Some(movement) = &mut self.movement {
            movement.deadline_ms = movement.deadline_ms.saturating_add(unwatched_ms);
        }
    }

    /// What a short press of the inside button asks for.
    ///
    /// Unless the lock is known to be locked, the press locks it.
    pub const fn button_action(&self) -> Action {
        match self.position {
            Position::Locked => Action::Unlock,
            Position::Unlocked | Position::Between | Position::Unknown => Action::Lock,
        }
    }

    /// Where the servo has to drive now, or `None` if it must rest.
    pub const fn moving_to(&self) -> Option<Action> {
        match self.movement {
            Some(Movement { action, .. }) => Some(action),
            None => None,
        }
    }

    /// Whether a movement is in progress.
    pub const fn is_moving(&self) -> bool {
        self.movement.is_some()
    }

    /// Whether the last movement was not confirmed.
    pub const fn is_jammed(&self) -> bool {
        self.jammed
    }

    /// What phones are told about the lock.
    pub const fn report(&self) -> LockReport {
        LockReport {
            status: self.status(),
            jammed: self.is_jammed(),
            measured: matches!(self.sensing, Sensing::Switches),
        }
    }

    /// The state to report. It is never "locked" while the lock is moving.
    pub const fn status(&self) -> LockStatus {
        if self.is_moving() {
            return LockStatus::NotFullyLocked;
        }
        match self.position {
            Position::Unknown => LockStatus::Unknown,
            Position::Locked => LockStatus::Locked,
            Position::Unlocked => LockStatus::Unlocked,
            Position::Between => LockStatus::NotFullyLocked,
        }
    }

    /// The state in the form the companion app's protocol uses.
    pub const fn lock_state(&self) -> LockState {
        match self.movement {
            Some(Movement {
                action: Action::Lock,
                ..
            }) => return LockState::Locking,
            Some(Movement {
                action: Action::Unlock,
                ..
            }) => return LockState::Unlocking,
            None => {}
        }
        if self.jammed {
            return LockState::Error;
        }
        match self.position {
            Position::Locked => LockState::Locked,
            Position::Unlocked => LockState::Unlocked,
            // The protocol has no word for "between".
            Position::Between | Position::Unknown => LockState::Unknown,
        }
    }

    /// Past events, oldest first.
    pub fn history(&self) -> impl Iterator<Item = &Record> {
        let (newer, older) = self.history.split_at(self.next_record);
        older.iter().chain(newer).flatten()
    }

    fn finish(&mut self, movement: Movement, now_ms: u64) -> LockEvent {
        self.movement = None;
        self.jammed = false;
        self.record(
            now_ms,
            LockEvent::Operated {
                action: movement.action,
                cause: Cause::Requested(movement.requester),
            },
        )
    }

    fn record(&mut self, at_ms: u64, event: LockEvent) -> LockEvent {
        self.history[self.next_record] = Some(Record { at_ms, event });
        self.next_record = (self.next_record + 1) % HISTORY_LEN;
        event
    }
}

/// Whether home apps need to hear the state again after this result.
///
/// An app shows the lock as busy from the tap until it hears the state. When no
/// movement follows, the state doesn't change, so it has to be sent anyway.
pub const fn needs_state_report(result: &Result<Accepted, DenyReason>) -> bool {
    match result {
        Ok(Accepted::Move(_) | Accepted::AlreadyMoving) => false,
        Ok(Accepted::AlreadyThere) | Err(_) => true,
    }
}

const fn target(action: Action) -> Position {
    match action {
        Action::Lock => Position::Locked,
        Action::Unlock => Position::Unlocked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    struct Home;

    impl Enrollment for Home {
        fn is_enrolled(&self, requester: Requester) -> bool {
            matches!(requester, Requester::MatterHome { fabric: 1, .. })
        }
    }

    const HOME: Requester = Requester::MatterHome { fabric: 1, node: 7 };

    fn controller(sensing: Sensing, start: Position) -> LockController {
        let mut lock = LockController::new(sensing);
        lock.set_servo_ready();
        lock.position_changed(start, 0);
        lock
    }

    fn ask(
        lock: &mut LockController,
        requester: Requester,
        action: Action,
        now_ms: u64,
    ) -> Result<Accepted, DenyReason> {
        let request = Request {
            requester,
            action,
            started_ms: now_ms,
        };
        lock.request(request, now_ms, &Home)
    }

    #[test]
    fn test_unlock_finishes_only_when_switch_confirms() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        assert_eq!(
            ask(&mut lock, HOME, Action::Unlock, 100),
            Ok(Accepted::Move(Action::Unlock))
        );
        assert_eq!(lock.status(), LockStatus::NotFullyLocked);
        assert_eq!(lock.position_changed(Position::Between, 200), None);
        assert_eq!(lock.tick(1_000), None);
        assert_eq!(
            lock.position_changed(Position::Unlocked, 1_100),
            Some(LockEvent::Operated {
                action: Action::Unlock,
                cause: Cause::Requested(HOME),
            })
        );
        assert_eq!(lock.status(), LockStatus::Unlocked);
        assert!(!lock.is_moving());
    }

    #[test]
    fn test_accepted_lock_is_not_reported_as_locked() {
        let mut lock = controller(Sensing::Switches, Position::Unlocked);
        ask(&mut lock, HOME, Action::Lock, 0).unwrap();
        assert_eq!(lock.status(), LockStatus::NotFullyLocked);
        assert_eq!(lock.lock_state(), LockState::Locking);
    }

    #[test]
    fn test_blocked_movement_is_a_jam() {
        let mut lock = controller(Sensing::Switches, Position::Unlocked);
        ask(&mut lock, HOME, Action::Lock, 0).unwrap();
        lock.position_changed(Position::Between, 300);
        assert_eq!(lock.tick(CONFIRM_TIMEOUT_MS - 1), None);
        assert_eq!(
            lock.tick(CONFIRM_TIMEOUT_MS),
            Some(LockEvent::Jammed {
                action: Action::Lock,
                requester: HOME,
            })
        );
        assert!(lock.is_jammed());
        assert_eq!(lock.status(), LockStatus::NotFullyLocked);
        assert_eq!(lock.lock_state(), LockState::Error);
        // It doesn't try again by itself.
        assert_eq!(lock.tick(60_000), None);
        assert!(!lock.is_moving());
    }

    #[test]
    fn test_unwatched_time_moves_the_deadline() {
        let mut lock = controller(Sensing::Switches, Position::Unlocked);
        ask(&mut lock, HOME, Action::Lock, 0).unwrap();
        lock.add_unwatched_time(3_000);
        assert_eq!(lock.tick(CONFIRM_TIMEOUT_MS + 2_999), None);
        assert!(matches!(
            lock.tick(CONFIRM_TIMEOUT_MS + 3_000),
            Some(LockEvent::Jammed { .. })
        ));
    }

    #[test]
    fn test_jam_clears_when_the_lock_settles() {
        let mut lock = controller(Sensing::Switches, Position::Unlocked);
        ask(&mut lock, HOME, Action::Lock, 0).unwrap();
        lock.position_changed(Position::Between, 300);
        lock.tick(CONFIRM_TIMEOUT_MS);
        assert_eq!(
            lock.position_changed(Position::Locked, 5_000),
            Some(LockEvent::Operated {
                action: Action::Lock,
                cause: Cause::Manual,
            })
        );
        assert!(!lock.is_jammed());
    }

    #[test]
    fn test_jam_clears_after_a_confirmed_retry() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        ask(&mut lock, HOME, Action::Unlock, 0).unwrap();
        lock.tick(CONFIRM_TIMEOUT_MS);
        assert!(lock.is_jammed());
        assert_eq!(lock.status(), LockStatus::Locked);
        ask(&mut lock, HOME, Action::Unlock, 3_000).unwrap();
        lock.position_changed(Position::Unlocked, 3_500);
        assert!(!lock.is_jammed());
    }

    #[test]
    fn test_hand_movement_is_recorded_as_manual() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        assert_eq!(lock.position_changed(Position::Between, 100), None);
        assert_eq!(lock.status(), LockStatus::NotFullyLocked);
        assert_eq!(
            lock.position_changed(Position::Unlocked, 200),
            Some(LockEvent::Operated {
                action: Action::Unlock,
                cause: Cause::Manual,
            })
        );
    }

    #[test]
    fn test_start_up_never_moves_or_reports_an_operation() {
        let mut lock = LockController::new(Sensing::Switches);
        lock.set_servo_ready();
        assert_eq!(lock.status(), LockStatus::Unknown);
        assert_eq!(lock.tick(60_000), None);
        assert_eq!(lock.position_changed(Position::Locked, 60_000), None);
        assert!(!lock.is_moving());
        assert_eq!(lock.status(), LockStatus::Locked);
        assert_eq!(lock.history().count(), 0);
    }

    #[test]
    fn test_already_in_position_does_not_move() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        assert_eq!(
            ask(&mut lock, HOME, Action::Lock, 0),
            Ok(Accepted::AlreadyThere)
        );
        assert!(!lock.is_moving());
    }

    #[test]
    fn test_request_while_moving_leaves_movement_alone() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        ask(&mut lock, HOME, Action::Unlock, 0).unwrap();
        assert_eq!(
            ask(&mut lock, Requester::Button, Action::Lock, 100),
            Err(DenyReason::Busy)
        );
        assert_eq!(lock.lock_state(), LockState::Unlocking);
        assert_eq!(lock.tick(CONFIRM_TIMEOUT_MS - 1), None);
        assert_eq!(
            lock.tick(CONFIRM_TIMEOUT_MS),
            Some(LockEvent::Jammed {
                action: Action::Unlock,
                requester: HOME,
            })
        );
    }

    #[test]
    fn test_repeat_of_the_current_movement_changes_nothing() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        ask(&mut lock, HOME, Action::Unlock, 0).unwrap();
        for requester in [HOME, Requester::Button] {
            assert_eq!(
                ask(&mut lock, requester, Action::Unlock, 100),
                Ok(Accepted::AlreadyMoving)
            );
        }
        // The repeat neither extends the time limit nor takes over as the cause.
        assert!(matches!(
            lock.tick(CONFIRM_TIMEOUT_MS),
            Some(LockEvent::Jammed {
                requester: HOME,
                ..
            })
        ));
    }

    #[test]
    fn test_repeat_still_has_to_pass_the_other_checks() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        ask(&mut lock, HOME, Action::Unlock, 0).unwrap();
        let removed = Requester::MatterHome { fabric: 2, node: 7 };
        for (requester, reason) in [
            (removed, DenyReason::NotEnrolled),
            (Requester::MatterPairing, DenyReason::NotProven),
        ] {
            assert_eq!(ask(&mut lock, requester, Action::Unlock, 100), Err(reason));
        }
        lock.set_remote_allowed(false);
        assert_eq!(
            ask(&mut lock, HOME, Action::Unlock, 100),
            Err(DenyReason::RemoteOff)
        );
    }

    #[test]
    fn test_denied_request_is_recorded_and_does_not_move() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        assert_eq!(
            ask(&mut lock, Requester::MatterPairing, Action::Unlock, 5),
            Err(DenyReason::NotProven)
        );
        assert!(!lock.is_moving());
        assert_eq!(
            lock.history().copied().collect::<Vec<_>>(),
            [Record {
                at_ms: 5,
                event: LockEvent::Denied {
                    action: Action::Unlock,
                    requester: Requester::MatterPairing,
                    reason: DenyReason::NotProven,
                },
            }]
        );
    }

    #[test]
    fn test_reset_refuses_requests() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        lock.begin_reset();
        assert_eq!(
            ask(&mut lock, Requester::Button, Action::Unlock, 0),
            Err(DenyReason::Resetting)
        );
    }

    #[test]
    fn test_remote_off_leaves_button_working() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        lock.set_remote_allowed(false);
        assert_eq!(
            ask(&mut lock, HOME, Action::Unlock, 0),
            Err(DenyReason::RemoteOff)
        );
        assert!(ask(&mut lock, Requester::Button, Action::Unlock, 0).is_ok());
    }

    #[test]
    fn test_button_locks_unless_known_locked() {
        for (position, action) in [
            (Position::Locked, Action::Unlock),
            (Position::Unlocked, Action::Lock),
            (Position::Between, Action::Lock),
            (Position::Unknown, Action::Lock),
        ] {
            let lock = controller(Sensing::Switches, position);
            assert_eq!(lock.button_action(), action);
        }
    }

    #[test]
    fn test_missing_switches_never_report_locked() {
        let mut lock = controller(Sensing::Switches, Position::Unknown);
        ask(&mut lock, Requester::Button, Action::Lock, 0).unwrap();
        assert!(matches!(
            lock.tick(CONFIRM_TIMEOUT_MS),
            Some(LockEvent::Jammed { .. })
        ));
        assert_eq!(lock.status(), LockStatus::Unknown);
    }

    #[test]
    fn test_bench_build_assumes_position_after_first_movement() {
        let mut lock = controller(Sensing::Assumed, Position::Locked);
        assert_eq!(lock.status(), LockStatus::Unknown);
        ask(&mut lock, HOME, Action::Lock, 0).unwrap();
        assert_eq!(lock.status(), LockStatus::NotFullyLocked);
        assert_eq!(lock.tick(ASSUMED_MOVE_MS - 1), None);
        assert_eq!(
            lock.tick(ASSUMED_MOVE_MS),
            Some(LockEvent::Operated {
                action: Action::Lock,
                cause: Cause::Requested(HOME),
            })
        );
        assert_eq!(lock.status(), LockStatus::Locked);
    }

    #[test]
    fn test_history_keeps_the_newest_in_order() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        for now_ms in 0..HISTORY_LEN as u64 + 3 {
            let _ = ask(&mut lock, Requester::MatterPairing, Action::Unlock, now_ms);
        }
        let times: Vec<u64> = lock.history().map(|record| record.at_ms).collect();
        assert_eq!(times, (3..HISTORY_LEN as u64 + 3).collect::<Vec<_>>());
    }

    #[test]
    fn test_report_says_whether_the_position_is_measured() {
        for (sensing, measured) in [(Sensing::Switches, true), (Sensing::Assumed, false)] {
            assert_eq!(LockController::new(sensing).report().measured, measured);
        }
    }

    #[test]
    fn test_request_before_the_servo_is_ready_is_refused() {
        let mut lock = LockController::new(Sensing::Switches);
        assert_eq!(
            ask(&mut lock, HOME, Action::Lock, 0),
            Err(DenyReason::NoServo)
        );
        assert_eq!(lock.moving_to(), None);
    }

    #[test]
    fn test_home_removed_after_a_command_is_refused() {
        struct Nobody;
        impl Enrollment for Nobody {
            fn is_enrolled(&self, _: Requester) -> bool {
                false
            }
        }
        let mut lock = controller(Sensing::Switches, Position::Locked);
        ask(&mut lock, HOME, Action::Unlock, 0).unwrap();
        lock.position_changed(Position::Unlocked, 400);
        let request = Request {
            requester: HOME,
            action: Action::Lock,
            started_ms: 500,
        };
        assert_eq!(
            lock.request(request, 500, &Nobody),
            Err(DenyReason::NotEnrolled)
        );
        assert!(!lock.is_moving());
    }

    #[test]
    fn test_unproven_request_learns_nothing_from_the_position() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        assert_eq!(
            ask(&mut lock, Requester::MatterPairing, Action::Lock, 0),
            Err(DenyReason::NotProven)
        );
        assert_eq!(lock.history().count(), 1);
        assert!(!lock.is_moving());
    }

    #[test]
    fn test_late_repeat_is_refused_and_keeps_the_deadline() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        ask(&mut lock, HOME, Action::Unlock, 10_000).unwrap();
        let late = Request {
            requester: HOME,
            action: Action::Unlock,
            started_ms: 0,
        };
        assert_eq!(lock.request(late, 10_100, &Home), Err(DenyReason::Expired));
        assert_eq!(lock.moving_to(), Some(Action::Unlock));
        assert_eq!(lock.tick(10_000 + CONFIRM_TIMEOUT_MS - 1), None);
        assert!(lock.tick(10_000 + CONFIRM_TIMEOUT_MS).is_some());
    }

    #[test]
    fn test_reset_lets_a_started_movement_finish() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        ask(&mut lock, HOME, Action::Unlock, 0).unwrap();
        lock.begin_reset();
        for action in [Action::Unlock, Action::Lock] {
            assert_eq!(
                ask(&mut lock, Requester::Button, action, 100),
                Err(DenyReason::Resetting)
            );
        }
        assert_eq!(
            lock.position_changed(Position::Unlocked, 400),
            Some(LockEvent::Operated {
                action: Action::Unlock,
                cause: Cause::Requested(HOME),
            })
        );
    }

    #[test]
    fn test_the_opposite_end_does_not_finish_a_movement() {
        let mut lock = controller(Sensing::Switches, Position::Between);
        ask(&mut lock, HOME, Action::Lock, 0).unwrap();
        assert_eq!(lock.position_changed(Position::Unlocked, 300), None);
        assert_eq!(lock.moving_to(), Some(Action::Lock));
        assert_eq!(
            lock.tick(CONFIRM_TIMEOUT_MS),
            Some(LockEvent::Jammed {
                action: Action::Lock,
                requester: HOME,
            })
        );
    }

    #[test]
    fn test_servo_rests_once_a_movement_ends() {
        // Confirmed by the switches.
        let mut lock = controller(Sensing::Switches, Position::Locked);
        assert_eq!(lock.moving_to(), None);
        ask(&mut lock, HOME, Action::Unlock, 0).unwrap();
        assert_eq!(lock.moving_to(), Some(Action::Unlock));
        lock.position_changed(Position::Unlocked, 400);
        assert_eq!(lock.moving_to(), None);
        // Jammed.
        ask(&mut lock, HOME, Action::Lock, 1_000).unwrap();
        lock.tick(1_000 + CONFIRM_TIMEOUT_MS);
        assert_eq!(lock.moving_to(), None);
    }

    #[test]
    fn test_steady_position_is_reported_once() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        assert!(lock.position_changed(Position::Unlocked, 100).is_some());
        for now_ms in [120, 140] {
            assert_eq!(lock.position_changed(Position::Unlocked, now_ms), None);
        }
        assert_eq!(lock.history().count(), 1);
    }

    #[test]
    fn test_history_records_every_kind_of_result() {
        let mut lock = controller(Sensing::Switches, Position::Locked);
        ask(&mut lock, HOME, Action::Unlock, 0).unwrap();
        lock.position_changed(Position::Unlocked, 400);
        lock.position_changed(Position::Locked, 1_000);
        ask(&mut lock, HOME, Action::Unlock, 2_000).unwrap();
        lock.tick(2_000 + CONFIRM_TIMEOUT_MS);
        assert_eq!(
            lock.history().copied().collect::<Vec<_>>(),
            [
                Record {
                    at_ms: 400,
                    event: LockEvent::Operated {
                        action: Action::Unlock,
                        cause: Cause::Requested(HOME),
                    },
                },
                Record {
                    at_ms: 1_000,
                    event: LockEvent::Operated {
                        action: Action::Lock,
                        cause: Cause::Manual,
                    },
                },
                Record {
                    at_ms: 2_000 + CONFIRM_TIMEOUT_MS,
                    event: LockEvent::Jammed {
                        action: Action::Unlock,
                        requester: HOME,
                    },
                },
            ]
        );
    }

    #[test]
    fn test_state_is_reported_when_no_movement_follows() {
        for (result, report) in [
            (Ok(Accepted::Move(Action::Lock)), false),
            (Ok(Accepted::AlreadyMoving), false),
            (Ok(Accepted::AlreadyThere), true),
            (Err(DenyReason::Busy), true),
        ] {
            assert_eq!(needs_state_report(&result), report, "{result:?}");
        }
    }

    proptest! {
        /// Whatever happens, "locked" is only ever reported when the last
        /// steady switch position was locked and nothing is moving.
        #[test]
        fn test_locked_always_means_switch_confirmed(
            steps in prop::collection::vec((0u8..7, 0u64..1_500), 0..60)
        ) {
            let mut lock = controller(Sensing::Switches, Position::Unknown);
            let mut switches = Position::Unknown;
            let mut now_ms = 0;
            for (step, wait_ms) in steps {
                now_ms += wait_ms;
                lock.tick(now_ms);
                match step {
                    0 => { let _ = ask(&mut lock, HOME, Action::Lock, now_ms); }
                    1 => { let _ = ask(&mut lock, HOME, Action::Unlock, now_ms); }
                    2 => {
                        let action = lock.button_action();
                        let _ = ask(&mut lock, Requester::Button, action, now_ms);
                    }
                    other => {
                        switches = [
                            Position::Unknown,
                            Position::Locked,
                            Position::Unlocked,
                            Position::Between,
                        ][usize::from(other - 3)];
                        lock.position_changed(switches, now_ms);
                    }
                }
                if lock.status() == LockStatus::Locked {
                    prop_assert_eq!(switches, Position::Locked);
                    prop_assert!(!lock.is_moving());
                }
            }
        }
    }
}
