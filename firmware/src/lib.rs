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

extern crate alloc;

pub mod components;
pub mod flash;
#[cfg(feature = "matter")]
pub mod matter;
pub mod phones;
pub mod radio;
pub mod random;
pub mod stack_usage;
