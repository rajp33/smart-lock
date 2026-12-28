use smart_lock_core::{
    Action, Command, ComponentId, DenyReason, ErrorCode, Requester, Response, Rgb,
    protocol::decode_command,
};

use crate::components::{
    ComponentRegistry,
    led::{LED_CHANNEL, LedCommand},
    lock,
};

/// Parse and dispatch one complete, bounded JSON command write.
pub fn handle_command(input: &[u8], registry: &ComponentRegistry) -> Response {
    let Ok(command) = decode_command(input) else {
        return Response::Error {
            code: ErrorCode::InvalidParameter,
        };
    };
    match command {
        Command::GetStatus => Response::Status {
            components: registry.status(),
            lock_state: registry.lock_state(),
        },
        Command::Lock => move_lock(registry, Action::Lock),
        Command::Unlock => move_lock(registry, Action::Unlock),
        Command::SetLedColor { r, g, b } => {
            if !registry.is_available(ComponentId::Led) {
                Response::Error {
                    code: ErrorCode::ComponentUnavailable,
                }
            } else if LED_CHANNEL
                .try_send(LedCommand::SetColor(Rgb::new(r, g, b)))
                .is_err()
            {
                Response::Error {
                    code: ErrorCode::InternalError,
                }
            } else {
                Response::Ok
            }
        }
    }
}

fn move_lock(registry: &ComponentRegistry, action: Action) -> Response {
    match lock::request(
        registry,
        Requester::OpenBluetooth,
        action,
        &lock::NobodyEnrolled,
    ) {
        Ok(_) => Response::Ok,
        Err(reason) => Response::Error {
            code: error_code(reason),
        },
    }
}

fn error_code(reason: DenyReason) -> ErrorCode {
    match reason {
        DenyReason::NoServo => ErrorCode::ComponentUnavailable,
        DenyReason::NotProven
        | DenyReason::NotEnrolled
        | DenyReason::Expired
        | DenyReason::Resetting
        | DenyReason::RemoteOff
        | DenyReason::Busy => ErrorCode::NotPermitted,
    }
}
