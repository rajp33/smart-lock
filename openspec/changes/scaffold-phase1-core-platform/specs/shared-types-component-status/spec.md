# Spec: Shared Types - Component Status

**Capability:** `shared-types/component-status`
**Change ID:** `scaffold-phase1-core-platform`

## Summary

Platform-agnostic type definitions for reporting hardware component availability and status. These types are shared between the ESP32-C6 firmware (`no_std`) and the companion app (`std`).

## ADDED Requirements

### Requirement: ComponentId enumeration

The `smart-lock-core` crate MUST provide a `ComponentId` enum that uniquely identifies each possible hardware component in the system.

**Acceptance Criteria:**
- Enum is `#[repr(u8)]` for deterministic serialization
- Derives `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`
- Conditionally derives `defmt::Format` when `defmt` feature enabled
- Includes variants for: `Button`, `Led`, `Servo`, `Nfc`, `Uwb`, `SecureElement`, `ReedSwitch`
- Provides `COUNT` constant for array sizing
- Implements `TryFrom<u8>` for deserialization

#### Scenario: Enumerate all component types
**Given** a firmware or app needs to iterate over possible components
**When** it accesses `ComponentId::COUNT`
**Then** it receives the total number of component variants (7)

#### Scenario: Serialize component ID to byte
**Given** a `ComponentId::Led` value
**When** converted to `u8` via `as u8`
**Then** the result is `1` (deterministic discriminant)

---

### Requirement: ComponentStatus structure

The `smart-lock-core` crate MUST provide a `ComponentStatus` struct that reports the detection state of all components.

**Acceptance Criteria:**
- Struct contains boolean fields for each component's availability
- Optionally contains detailed status for detected components
- Derives `Debug`, `Clone`, `PartialEq`, `Eq`
- Conditionally derives `defmt::Format` when `defmt` feature enabled
- Default implementation marks all components as unavailable
- Provides `is_available(ComponentId) -> bool` method

#### Scenario: Query button availability
**Given** a `ComponentStatus` with `button: true`
**When** calling `status.is_available(ComponentId::Button)`
**Then** the method returns `true`

#### Scenario: Default status is all unavailable
**Given** a new `ComponentStatus::default()`
**When** checking any component availability
**Then** all components report `false`

---

### Requirement: LedStatus detail structure

The `smart-lock-core` crate MUST provide a `LedStatus` struct with current LED state details.

**Acceptance Criteria:**
- Contains `current_color: Rgb` field
- `Rgb` struct has `r`, `g`, `b` fields (each `u8`)
- Derives `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`
- Conditionally derives `defmt::Format` when `defmt` feature enabled

#### Scenario: Report LED color
**Given** an LED showing blue color
**When** serializing `LedStatus { current_color: Rgb { r: 0, g: 0, b: 255 } }`
**Then** the color values are preserved through serialization

---

### Requirement: no_std compatibility

All component status types MUST be usable in `no_std` environments.

**Acceptance Criteria:**
- No dependency on `std` or `alloc` crates
- All types are `Copy` or use fixed-size arrays (no `Vec`, `String`)
- `defmt` integration is feature-gated, not mandatory

#### Scenario: Use types in firmware
**Given** firmware code with `#![no_std]`
**When** importing `ComponentStatus` from `smart-lock-core`
**Then** compilation succeeds without std library

## Cross-References

- **Related:** `shared-types/commands` - uses `ComponentStatus` in `Response::Status`
- **Related:** `firmware/component-detection` - constructs `ComponentStatus` from registry
