//! BLE GATT transport for local companion-app communication.
//!
//! Security note: this development service does not authenticate peers. Do not expose
//! actuator command writes in a deployed lock until pairing/authentication is added.

pub mod advertising;
pub mod commands;
pub mod gatt;

pub use gatt::ble_gatt_task;
