use smart_lock_core::{Command, ComponentId, ErrorCode, Response, Rgb, protocol::decode_command};

use crate::components::{
    ComponentRegistry,
    led::{LED_CHANNEL, LedCommand},
    servo::{request_lock, request_unlock},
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
        Command::Lock => request_lock(registry).map_or_else(
            |error| Response::Error {
                code: error_code(error),
            },
            |_| Response::Ok,
        ),
        Command::Unlock => request_unlock(registry).map_or_else(
            |error| Response::Error {
                code: error_code(error),
            },
            |_| Response::Ok,
        ),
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

fn error_code(error: crate::components::servo::ServoCommandError) -> ErrorCode {
    use crate::components::servo::ServoCommandError;
    match error {
        ServoCommandError::Unavailable => ErrorCode::ComponentUnavailable,
        ServoCommandError::QueueFull => ErrorCode::InternalError,
        ServoCommandError::Busy => ErrorCode::NotPermitted,
    }
}
