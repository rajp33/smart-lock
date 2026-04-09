# Spec: Firmware - Component Detection Framework

**Capability:** `firmware/component-detection`
**Change ID:** `scaffold-phase1-core-platform`

## Summary

A runtime component detection framework for the ESP32-C6 firmware that probes for optional hardware at boot time and maintains a registry of available components. This enables graceful degradation when hardware is missing.

## ADDED Requirements

### Requirement: ComponentRegistry structure

The firmware MUST provide a `ComponentRegistry` struct that tracks which hardware components are detected and available.

**Acceptance Criteria:**
- Fixed-size internal storage (no heap allocation for registry itself)
- Thread-safe read access (multiple tasks can query)
- Single-writer model (only probe phase writes)
- Provides `is_available(ComponentId) -> bool` method
- Provides `status() -> ComponentStatus` method to export full state
- Static lifetime for sharing across async tasks

#### Scenario: Query component availability
**Given** a `ComponentRegistry` with button detected but LED not detected
**When** calling `registry.is_available(ComponentId::Button)`
**Then** the method returns `true`
**And** calling `registry.is_available(ComponentId::Led)` returns `false`

#### Scenario: Export status for protocol response
**Given** a `ComponentRegistry` with some components detected
**When** calling `registry.status()`
**Then** it returns a `ComponentStatus` struct matching the detection state

---

### Requirement: Probe-with-timeout pattern

Each component probe MUST use a timeout to prevent hangs when hardware is missing.

**Acceptance Criteria:**
- Default probe timeout is 500ms per component
- Timeout is configurable per component type
- Probe returns `Option<Handle>` where `None` indicates detection failure
- Timeout exceeded logs a warning via `defmt`
- Probe failures do not panic or halt boot

#### Scenario: LED not connected
**Given** the WS2812B LED is not physically connected
**When** the LED probe runs with 500ms timeout
**Then** the probe returns `None` after timeout
**And** logs `warn!("LED probe timed out")`
**And** boot continues normally

#### Scenario: Button always present
**Given** the DevKit button on IO0 is always connected
**When** the button probe runs
**Then** the probe returns `Some(ButtonHandle)` immediately (no timeout needed for GPIO)

---

### Requirement: Boot-time component detection

The firmware MUST perform component detection during boot, after radio initialization but before entering the main loop.

**Acceptance Criteria:**
- Detection runs after `esp_radio::init()` completes
- Detection runs after Embassy scheduler is started
- Multiple probes can run concurrently where hardware allows
- Boot logs summary of detected components
- Total detection phase completes within 2 seconds

#### Scenario: Boot with all Phase 1 components
**Given** button and LED are both connected
**When** the firmware boots
**Then** it logs `info!("Component detection: Button=OK, LED=OK")`
**And** both components are marked available in registry

#### Scenario: Boot with only ESP32-C6
**Given** no optional components are connected (DevKit only)
**When** the firmware boots
**Then** it logs `info!("Component detection: Button=OK, LED=MISSING")`
**And** only button is marked available in registry
**And** boot completes successfully

---

### Requirement: Component detection logging

All component detection results MUST be logged via `defmt` for debugging.

**Acceptance Criteria:**
- Each probe start logs `debug!("Probing <component>...")`
- Each probe success logs `info!("<component> detected")`
- Each probe failure logs `warn!("<component> not detected")` or `info!` if expected to be optional
- Summary log at end of detection phase
- Log levels: `info` for normal operation, `warn` for unexpected missing, `debug` for verbose

#### Scenario: LED detection logging
**Given** LED is being probed
**When** probe succeeds
**Then** logs `debug!("Probing LED on IO2...")` followed by `info!("LED detected: WS2812B")`

---

### Requirement: Static registry lifetime

The `ComponentRegistry` MUST have a `'static` lifetime to be safely shared across async tasks.

**Acceptance Criteria:**
- Registry created once at boot in `main`
- Uses `static_cell` or similar pattern for static allocation
- Reference can be passed to spawned Embassy tasks
- No runtime borrowing issues

#### Scenario: Share registry with button task
**Given** a `ComponentRegistry` in a static cell
**When** spawning `button_task` with `&'static ComponentRegistry`
**Then** the task can call `registry.is_available()` at any time

## Cross-References

- **Depends on:** `shared-types/component-status` - uses `ComponentId` and `ComponentStatus`
- **Used by:** `firmware/button-input` - registers button availability
- **Used by:** `firmware/led-status` - registers LED availability
- **Used by:** Future BLE GATT service - queries registry for status responses
