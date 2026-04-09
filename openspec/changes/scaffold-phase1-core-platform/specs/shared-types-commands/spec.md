# Spec: Shared Types - Commands

**Capability:** `shared-types/commands`
**Change ID:** `scaffold-phase1-core-platform`

## Summary

Platform-agnostic type definitions for the command/response protocol between the companion app and the smart lock firmware. These types will be serialized to JSON for BLE and HTTP communication in Phase 2.

## ADDED Requirements

### Requirement: Command enumeration

The `smart-lock-core` crate MUST provide a `Command` enum representing all commands the companion app can send to the lock.

**Acceptance Criteria:**
- Enum variants for Phase 1: `GetStatus`
- Stub variants for future phases (commented or feature-gated): `Lock`, `Unlock`, `ServoSetAngle`, `ServoSavePositions`, `WifiConfig`
- Derives `Debug`, `Clone`, `PartialEq`, `Eq`
- Conditionally derives `defmt::Format` when `defmt` feature enabled
- Prepared for `serde::Deserialize` (Phase 2)

#### Scenario: Parse GetStatus command
**Given** the companion app wants to query lock status
**When** sending a `Command::GetStatus`
**Then** the firmware can match on this variant

#### Scenario: Extensibility for future commands
**Given** Phase 2 adds `ServoSetAngle` command
**When** the command enum is extended
**Then** existing code using `Command::GetStatus` continues to work

---

### Requirement: Response enumeration

The `smart-lock-core` crate MUST provide a `Response` enum representing all responses the lock can send to the companion app.

**Acceptance Criteria:**
- Variants: `Status(ComponentStatus)`, `Ok`, `Error(ErrorCode)`
- Derives `Debug`, `Clone`, `PartialEq`, `Eq`
- Conditionally derives `defmt::Format` when `defmt` feature enabled
- Prepared for `serde::Serialize` (Phase 2)

#### Scenario: Respond with component status
**Given** the firmware handles `Command::GetStatus`
**When** constructing the response
**Then** it returns `Response::Status(component_status)` with current detection state

#### Scenario: Respond with error
**Given** an invalid command is received
**When** constructing the error response
**Then** it returns `Response::Error(ErrorCode::InvalidCommand)`

---

### Requirement: ErrorCode enumeration

The `smart-lock-core` crate MUST provide an `ErrorCode` enum for protocol error responses.

**Acceptance Criteria:**
- Variants: `InvalidCommand`, `ComponentUnavailable`, `Timeout`, `Internal`
- `#[repr(u8)]` for deterministic serialization
- Derives `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`
- Conditionally derives `defmt::Format` when `defmt` feature enabled

#### Scenario: Report unavailable component
**Given** a command targets a component that was not detected
**When** the firmware processes the command
**Then** it responds with `Response::Error(ErrorCode::ComponentUnavailable)`

---

### Requirement: no_std compatibility

All command protocol types MUST be usable in `no_std` environments.

**Acceptance Criteria:**
- No dependency on `std` or `alloc` crates for type definitions
- String-like data uses fixed-size arrays or references, not `String`
- `serde` integration is feature-gated, not mandatory

#### Scenario: Use types in firmware
**Given** firmware code with `#![no_std]`
**When** importing `Command`, `Response` from `smart-lock-core`
**Then** compilation succeeds without std library

## Cross-References

- **Depends on:** `shared-types/component-status` - `Response::Status` contains `ComponentStatus`
- **Used by:** `firmware/component-detection` - constructs responses
- **Used by:** Future BLE GATT service (Phase 2)
- **Used by:** Future HTTP API (Phase 2)
