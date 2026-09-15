#![cfg_attr(not(test), no_std)]

//! Smart Lock Core Library
//!
//! This library contains the hardware-agnostic business logic for the smart lock.
//! It can be tested with standard Rust unit tests and used in the embedded firmware.

pub mod ble;
pub mod component;
pub mod lock_state;
pub mod protocol;

// Re-export main types
pub use component::{ComponentId, ComponentStatus, LedStatus, Rgb};
pub use lock_state::{LockCommand, LockState};
pub use protocol::{Command, ErrorCode, ProtocolError, Response};
