#![cfg_attr(not(test), no_std)]

//! Smart Lock Core Library
//!
//! This library contains the hardware-agnostic business logic for the smart lock.
//! It can be tested with standard Rust unit tests and used in the embedded firmware.

#[cfg(feature = "access")]
extern crate alloc;

#[cfg(feature = "access")]
pub mod access;
pub mod ble;
pub mod button;
pub mod component;
pub mod controller;
pub mod lock_state;
pub mod matter;
pub mod permission;
pub mod position;
pub mod protocol;
pub mod setup_code;

// Re-export main types
pub use button::{ButtonEvent, ButtonTracker};
pub use component::{ComponentId, ComponentStatus, LedStatus, Rgb};
pub use controller::{
    Accepted, Cause, HISTORY_LEN, LockController, LockEvent, LockReport, LockStatus, Record,
    Sensing,
};
pub use lock_state::LockState;
pub use permission::{Action, DenyReason, Enrollment, Request, Requester};
pub use position::{Position, PositionFilter, SwitchFault, SwitchLine, SwitchReading};
pub use protocol::{Command, ErrorCode, ProtocolError, Response};
pub use setup_code::SetupCode;
