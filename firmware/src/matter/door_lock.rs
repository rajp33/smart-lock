//! The Matter door lock: turns home app commands into requests to the lock,
//! and the lock's state and events into Matter reports.

use core::num::NonZeroU8;

use defmt::warn;
use embassy_futures::select::{Either, select};
use rs_matter_embassy::matter::Matter;
use rs_matter_embassy::matter::dm::clusters::decl::door_lock::{
    self as decl, AlarmCodeEnum, AttributeId, ClusterHandler, CommandId, DlLockState, DlLockType,
    DlSupportedOperatingModes, DoorLockAlarm, EventId, FULL_CLUSTER, HandlerAdaptor,
    LockDoorRequest, LockOperation, LockOperationError, LockOperationTypeEnum, OperatingModeEnum,
    OperationErrorEnum, OperationSourceEnum, UnlockDoorRequest,
};
use rs_matter_embassy::matter::dm::{
    Cluster, Dataver, EndptId, HandlerContext, InvokeContext, LifecycleOp, OperationContext,
    ReadContext, WriteContext,
};
use rs_matter_embassy::matter::error::{Error, ErrorCode};
use rs_matter_embassy::matter::persist::{Persist, VENDOR_KEYS_START};
use rs_matter_embassy::matter::tlv::{Nullable, TLVBuilderParent};
use rs_matter_embassy::matter::transport::session::SessionMode;
use rs_matter_embassy::matter::with;
use smart_lock_core::matter::{self as values, OperatingMode, SUPPORTED_OPERATING_MODES};
use smart_lock_core::{Action, Cause, ComponentId, DenyReason, Enrollment, LockEvent, Requester};

use crate::components::{ComponentRegistry, lock};

/// Refuse the commands of door lock features this lock doesn't offer. Matter
/// doesn't list them, so home apps don't send them.
macro_rules! not_offered {
    ($($name:ident($request:ident);)*) => {$(
        fn $name(&self, _ctx: impl InvokeContext, _request: decl::$request<'_>) -> Result<(), Error> {
            Err(ErrorCode::CommandNotFound.into())
        }
    )*};
    ($($name:ident($request:ident) -> $response:ident;)*) => {$(
        fn $name<P: TLVBuilderParent>(
            &self,
            _ctx: impl InvokeContext,
            _request: decl::$request<'_>,
            _response: decl::$response<P>,
        ) -> Result<P, Error> {
            Err(ErrorCode::CommandNotFound.into())
        }
    )*};
}

/// Where the operating mode is saved.
const OPERATING_MODE_KEY: u16 = VENDOR_KEYS_START;

/// Looks up homes in Matter's own list, so a removed home is refused at once.
struct PairedHomes<'a>(&'a Matter<'a>);

impl Enrollment for PairedHomes<'_> {
    fn is_enrolled(&self, requester: Requester) -> bool {
        match requester {
            Requester::MatterHome { fabric, .. } => NonZeroU8::new(fabric).is_some_and(|fabric| {
                self.0
                    .with_state(|state| state.fabrics.get(fabric).is_some())
            }),
            Requester::Button | Requester::MatterPairing | Requester::OpenBluetooth => false,
        }
    }
}

/// Handler of the Matter Door Lock cluster.
pub struct DoorLockHandler<'a> {
    dataver: Dataver,
    endpoint_id: EndptId,
    matter: &'a Matter<'a>,
    registry: &'static ComponentRegistry,
}

impl<'a> DoorLockHandler<'a> {
    /// Create the handler for the lock on `endpoint_id`.
    pub const fn new(
        dataver: Dataver,
        endpoint_id: EndptId,
        matter: &'a Matter<'a>,
        registry: &'static ComponentRegistry,
    ) -> Self {
        Self {
            dataver,
            endpoint_id,
            matter,
            registry,
        }
    }

    /// Adapt the handler to the general `rs-matter` handler trait.
    pub const fn adapt(self) -> HandlerAdaptor<Self> {
        HandlerAdaptor(self)
    }

    /// Ask the lock to move, on behalf of whoever sent the command.
    fn request(&self, ctx: impl OperationContext, action: Action) -> Result<(), Error> {
        use rs_matter_embassy::matter::Transaction as _;

        let requester = ctx.transaction_id().with_state(self.matter, |state| {
            let session = ctx.transaction_id().session(state.sessions);
            Ok(match session.get_session_mode() {
                SessionMode::Case { fab_idx, .. } => Requester::MatterHome {
                    fabric: fab_idx.get(),
                    node: session.get_peer_node_id().unwrap_or_default(),
                },
                // Group messages can't be timed, so Matter refuses them before
                // they get here. Nothing but a home's own session proves who asks.
                SessionMode::Pase { .. } | SessionMode::Group { .. } | SessionMode::PlainText => {
                    Requester::MatterPairing
                }
            })
        })?;

        lock::request(self.registry, requester, action, &PairedHomes(self.matter))
            .map(|_| ())
            .map_err(|reason| {
                match reason {
                    DenyReason::Busy => ErrorCode::Busy,
                    DenyReason::NotProven | DenyReason::NotEnrolled => ErrorCode::UnsupportedAccess,
                    DenyReason::RemoteOff | DenyReason::Resetting => ErrorCode::InvalidInState,
                    DenyReason::Expired | DenyReason::NoServo => ErrorCode::Failure,
                }
                .into()
            })
    }

    fn report(&self, ctx: impl HandlerContext, event: LockEvent) -> Result<(), Error> {
        match event {
            LockEvent::Operated { action, cause } => {
                let (fabric, node) = home(cause);
                LockOperation::emit_for(&ctx, self.endpoint_id, |event| {
                    event
                        .lock_operation_type(operation_type(action))?
                        .operation_source(operation_source(cause))?
                        .user_index(Nullable::none())?
                        .fabric_index(fabric)?
                        .source_node(node)?
                        .credentials()?
                        .none()
                        .end()
                })?;
            }
            LockEvent::Jammed { .. } => {
                DoorLockAlarm::emit_for(&ctx, self.endpoint_id, |event| {
                    event.alarm_code(AlarmCodeEnum::LockJammed)?.end()
                })?;
            }
            LockEvent::Denied {
                action,
                requester: requester @ Requester::MatterHome { .. },
                reason,
            } => {
                let cause = Cause::Requested(requester);
                let (fabric, node) = home(cause);
                LockOperationError::emit_for(&ctx, self.endpoint_id, |event| {
                    event
                        .lock_operation_type(operation_type(action))?
                        .operation_source(operation_source(cause))?
                        .operation_error(operation_error(reason))?
                        .user_index(Nullable::none())?
                        .fabric_index(fabric)?
                        .source_node(node)?
                        .credentials()?
                        .none()
                        .end()
                })?;
            }
            // Only refusals of home apps are reported to home apps.
            LockEvent::Denied { .. } => {}
        }
        Ok(())
    }
}

impl ClusterHandler for DoorLockHandler<'_> {
    const CLUSTER: Cluster<'static> = FULL_CLUSTER
        .with_attrs(with!(required))
        .with_cmds(with!(CommandId::LockDoor | CommandId::UnlockDoor))
        .with_events(with!(
            EventId::DoorLockAlarm | EventId::LockOperation | EventId::LockOperationError
        ));

    fn dataver(&self) -> u32 {
        self.dataver.get()
    }

    fn dataver_changed(&self) {
        self.dataver.changed();
    }

    fn lifecycle(&self, ctx: impl HandlerContext, op: LifecycleOp) -> Result<(), Error> {
        match op {
            LifecycleOp::Startup => {
                let saved = Persist::strict(ctx.kv()).load_tlv::<u8>(OPERATING_MODE_KEY)?;
                let mode = saved
                    .and_then(OperatingMode::from_matter)
                    .unwrap_or_default();
                lock::set_remote_allowed(mode.remote_allowed());
            }
            LifecycleOp::FactoryReset => Persist::strict(ctx.kv()).remove(OPERATING_MODE_KEY)?,
            LifecycleOp::FabricRemoval { .. }
            | LifecycleOp::FailSafeCommit
            | LifecycleOp::FailSafeExpiry => {}
        }
        Ok(())
    }

    async fn run(&self, ctx: impl HandlerContext) -> Result<(), Error> {
        loop {
            match select(lock::EVENTS.receive(), lock::STATUS_CHANGED.wait()).await {
                Either::First(event) => {
                    // A full event buffer must not stop the lock from reporting its state.
                    if let Err(error) = self.report(&ctx, event) {
                        warn!("Matter: event not sent: {}", defmt::Debug2Format(&error));
                    }
                }
                Either::Second(()) => ctx.notify_attr_changed(
                    self.endpoint_id,
                    Self::CLUSTER.id,
                    AttributeId::LockState as _,
                ),
            }
        }
    }

    fn lock_state(&self, _ctx: impl ReadContext) -> Result<Nullable<DlLockState>, Error> {
        Ok(match values::lock_state(lock::status()) {
            None => Nullable::none(),
            Some(1) => Nullable::some(DlLockState::Locked),
            Some(2) => Nullable::some(DlLockState::Unlocked),
            Some(_) => Nullable::some(DlLockState::NotFullyLocked),
        })
    }

    fn lock_type(&self, _ctx: impl ReadContext) -> Result<DlLockType, Error> {
        Ok(DlLockType::DeadBolt)
    }

    fn actuator_enabled(&self, _ctx: impl ReadContext) -> Result<bool, Error> {
        Ok(self.registry.is_available(ComponentId::Servo))
    }

    fn operating_mode(&self, _ctx: impl ReadContext) -> Result<OperatingModeEnum, Error> {
        Ok(if lock::remote_allowed() {
            OperatingModeEnum::Normal
        } else {
            OperatingModeEnum::NoRemoteLockUnlock
        })
    }

    fn supported_operating_modes(
        &self,
        _ctx: impl ReadContext,
    ) -> Result<DlSupportedOperatingModes, Error> {
        Ok(DlSupportedOperatingModes::from_bits_truncate(
            SUPPORTED_OPERATING_MODES,
        ))
    }

    fn set_operating_mode(
        &self,
        ctx: impl WriteContext,
        value: OperatingModeEnum,
    ) -> Result<(), Error> {
        let mode = OperatingMode::from_matter(value as u8).ok_or(ErrorCode::ConstraintError)?;
        // Save first, so the lock never runs in a mode that a power cut would undo.
        Persist::strict(ctx.kv()).store_tlv(OPERATING_MODE_KEY, mode.to_matter())?;
        lock::set_remote_allowed(mode.remote_allowed());
        ctx.notify_changed();
        Ok(())
    }

    fn handle_lock_door(
        &self,
        ctx: impl InvokeContext,
        _request: LockDoorRequest<'_>,
    ) -> Result<(), Error> {
        self.request(ctx, Action::Lock)
    }

    fn handle_unlock_door(
        &self,
        ctx: impl InvokeContext,
        _request: UnlockDoorRequest<'_>,
    ) -> Result<(), Error> {
        self.request(ctx, Action::Unlock)
    }

    not_offered! {
        handle_unlock_with_timeout(UnlockWithTimeoutRequest);
        handle_set_week_day_schedule(SetWeekDayScheduleRequest);
        handle_clear_week_day_schedule(ClearWeekDayScheduleRequest);
        handle_set_year_day_schedule(SetYearDayScheduleRequest);
        handle_clear_year_day_schedule(ClearYearDayScheduleRequest);
        handle_set_holiday_schedule(SetHolidayScheduleRequest);
        handle_clear_holiday_schedule(ClearHolidayScheduleRequest);
        handle_set_user(SetUserRequest);
        handle_clear_user(ClearUserRequest);
        handle_clear_credential(ClearCredentialRequest);
        handle_unbolt_door(UnboltDoorRequest);
        handle_set_aliro_reader_config(SetAliroReaderConfigRequest);
    }

    not_offered! {
        handle_get_week_day_schedule(GetWeekDayScheduleRequest) -> GetWeekDayScheduleResponseBuilder;
        handle_get_year_day_schedule(GetYearDayScheduleRequest) -> GetYearDayScheduleResponseBuilder;
        handle_get_holiday_schedule(GetHolidayScheduleRequest) -> GetHolidayScheduleResponseBuilder;
        handle_get_user(GetUserRequest) -> GetUserResponseBuilder;
        handle_set_credential(SetCredentialRequest) -> SetCredentialResponseBuilder;
        handle_get_credential_status(GetCredentialStatusRequest) -> GetCredentialStatusResponseBuilder;
    }

    fn handle_clear_aliro_reader_config(&self, _ctx: impl InvokeContext) -> Result<(), Error> {
        Err(ErrorCode::CommandNotFound.into())
    }
}

/// The home and device to name in an event. Null unless a home app asked.
fn home(cause: Cause) -> (Nullable<u8>, Nullable<u64>) {
    match cause {
        Cause::Requested(Requester::MatterHome { fabric, node }) => {
            (Nullable::some(fabric), Nullable::some(node))
        }
        Cause::Requested(
            Requester::Button | Requester::MatterPairing | Requester::OpenBluetooth,
        )
        | Cause::Manual => (Nullable::none(), Nullable::none()),
    }
}

fn operation_type(action: Action) -> LockOperationTypeEnum {
    match action {
        Action::Lock => LockOperationTypeEnum::Lock,
        Action::Unlock => LockOperationTypeEnum::Unlock,
    }
}

fn operation_source(cause: Cause) -> OperationSourceEnum {
    match values::operation_source(cause) {
        1 => OperationSourceEnum::Manual,
        2 => OperationSourceEnum::ProprietaryRemote,
        5 => OperationSourceEnum::Button,
        7 => OperationSourceEnum::Remote,
        _ => OperationSourceEnum::Unspecified,
    }
}

fn operation_error(reason: DenyReason) -> OperationErrorEnum {
    match reason {
        DenyReason::RemoteOff => OperationErrorEnum::Restricted,
        DenyReason::NotProven
        | DenyReason::NotEnrolled
        | DenyReason::Expired
        | DenyReason::Resetting
        | DenyReason::Busy
        | DenyReason::NoServo => OperationErrorEnum::Unspecified,
    }
}
