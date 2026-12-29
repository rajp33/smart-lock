#![no_std]
#![cfg_attr(feature = "matter", recursion_limit = "256")]

// For embedded projects using HAL crates, traditional #[test] unit tests
// don't work because dependencies only support embedded targets.
//
// Use defmt-test integration tests in tests/ directory instead.
// These run on actual hardware or in the Wokwi simulator.
//
// If you need to test pure business logic without hardware dependencies,
// extract it into a separate module/crate that can be tested with std.

#[cfg(all(feature = "matter", feature = "open-bluetooth"))]
compile_error!(
    "Matter builds must leave out the open Bluetooth service: use --no-default-features --features matter"
);

#[cfg(feature = "matter")]
extern crate alloc;

#[cfg(feature = "open-bluetooth")]
pub mod ble;
pub mod components;
#[cfg(feature = "matter")]
pub mod matter;
#[cfg(feature = "matter")]
pub mod stack_usage;
