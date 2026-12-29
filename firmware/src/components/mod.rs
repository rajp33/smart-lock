//! Component detection and management for the smart lock firmware.
//!
//! This module provides runtime hardware detection and management for optional
//! peripherals. Components are probed at boot and tracked in a central registry.

pub mod button;
pub mod led;
pub mod lock;
pub mod nfc;
pub mod position;
pub mod registry;
pub mod servo;
pub mod uwb;

pub use registry::ComponentRegistry;
