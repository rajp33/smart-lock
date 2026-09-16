# Tasks: Scaffold Phase 1 Core Platform

**Change ID:** `scaffold-phase1-core-platform`

## Overview

Ordered implementation tasks for Phase 1 component detection framework. Tasks are organized for incremental delivery with validation at each step.

> Historical scope note: this checklist predates later servo, NFC, and UWB work. It records task intent, not the repository's complete current status. See `README.md` for the implemented/planned boundary. Hardware confirmation is intentionally narrow: GPIO0 button input successfully toggles the GPIO22 servo; no LED, NFC, UWB, or BLE hardware validation is claimed.

## Prerequisites

- [x] ESP32-C6 firmware boots successfully
- [x] Embassy async runtime working
- [x] RTT logging operational
- [x] Radio initialization (WiFi, BLE) complete
- [x] smart-lock-core workspace member exists

---

## Task Group 1: Shared Types (smart-lock-core)

These tasks can be done in parallel with firmware work.

### Task 1.1: Add component status types

**File:** `smart-lock-core/src/component.rs`

- [x] Create `ComponentId` enum with all component variants
- [x] Add `#[repr(u8)]` and derive traits
- [x] Implement `COUNT` constant
- [x] Create `Rgb` struct for color values
- [x] Create `LedStatus` struct
- [x] Create `ComponentStatus` struct with boolean flags
- [x] Implement `Default` for `ComponentStatus`
- [x] Implement `is_available(ComponentId) -> bool`
- [x] Add conditional `defmt::Format` derives

**Validation:**
```bash
cd smart-lock-core && cargo test
```

### Task 1.2: Add command protocol types

**File:** `smart-lock-core/src/protocol.rs`

- [x] Create `Command` enum with `GetStatus` variant
- [x] Add commented stubs for future commands
- [x] Create `ErrorCode` enum
- [x] Create `Response` enum with `Status`, `Ok`, `Error` variants
- [x] Add conditional `defmt::Format` derives

**Validation:**
```bash
cd smart-lock-core && cargo test
```

### Task 1.3: Export new modules from lib.rs

**File:** `smart-lock-core/src/lib.rs`

- [x] Add `pub mod component;`
- [x] Add `pub mod protocol;`
- [x] Add re-exports for commonly used types

**Validation:**
```bash
cd smart-lock-core && cargo test
cargo build -p smart-lock  # Verify firmware still compiles
```

---

## Task Group 2: Component Detection Framework (firmware)

### Task 2.1: Create components module structure

**Files:**
- `firmware/src/components/mod.rs`
- `firmware/src/components/registry.rs`

- [x] Create `firmware/src/components/` directory
- [x] Create `mod.rs` with submodule declarations
- [x] Create `ComponentRegistry` struct with `[bool; ComponentId::COUNT]` storage
- [x] Implement `new()` constructor (all false)
- [x] Implement `mark_available(ComponentId)`
- [x] Implement `is_available(ComponentId) -> bool`
- [x] Implement `status() -> ComponentStatus`
- [x] Use `static_cell::StaticCell` for static registry

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 2.2: Add static registry to main.rs

**File:** `firmware/src/bin/main.rs`

- [x] Import `static_cell::StaticCell`
- [x] Create `static REGISTRY: StaticCell<ComponentRegistry>`
- [x] Initialize registry after radio setup
- [x] Log "Component registry initialized"

**Validation:**
```bash
cargo build -p smart-lock
# Flash and check RTT output shows registry log
```

---

## Task Group 3: Button Input

### Task 3.1: Create button module

**File:** `firmware/src/components/button.rs`

- [x] Create `ButtonHandle` struct wrapping `Input<'static>`
- [x] Create `ButtonEvent` enum: `Pressed`, `Released { duration_ms: u32 }`, `LongPress`
- [x] Create `probe_button(pin) -> Option<ButtonHandle>` function
- [x] Add GPIO read in probe to verify pin works
- [x] Log probe result

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 3.2: Implement button task

**File:** `firmware/src/components/button.rs`

- [x] Create `#[embassy_executor::task] async fn button_task(...)`
- [x] Accept `&'static ComponentRegistry` and `ButtonHandle`
- [x] Implement polling loop with 20ms debounce
- [x] Detect press (HIGH→LOW transition)
- [x] Detect release (LOW→HIGH transition)
- [x] Calculate press duration
- [x] Log press/release events
- [x] Detect long press (>3s)

**Validation:**
```bash
cargo build -p smart-lock
# Flash and verify button press logs appear in RTT
```

### Task 3.3: Integrate button in main.rs

**File:** `firmware/src/bin/main.rs`

- [x] Import button module
- [x] Call `probe_button(io.pins.gpio0)` after registry init
- [x] If probe succeeds, mark button available in registry
- [x] Spawn `button_task` with registry reference and handle
- [x] Log button detection status

**Validation:**
```bash
cargo build -p smart-lock
# Flash to DevKit, press button, verify logs
```

---

## Task Group 4: LED Status

**Dependency:** Can be done in parallel with Task Group 3

### Task 4.1: Add LED dependencies

**File:** `firmware/Cargo.toml`

- [x] RMT peripheral is available in esp-hal (no additional crates needed)

**Note:** Used esp-hal's built-in RMT support instead of smart-leds crate for direct WS2812B control.

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 4.2: Create LED module

**File:** `firmware/src/components/led.rs`

- [x] Create `LedHandle` struct wrapping RMT driver
- [x] Create `StatusIndication` enum: `Idle`, `Active`, `Error`, `Pairing`, `Locked`, `Unlocked`
- [x] Create `probe_led(pin) -> Option<LedHandle>` function
- [x] Initialize RMT peripheral for WS2812B timing
- [x] Log probe result

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 4.3: Implement LED API

**File:** `firmware/src/components/led.rs`

- [x] Implement `set_color(r, g, b)` on `LedHandle`
- [x] Apply brightness limiting (max 128)
- [x] Implement `show_status(StatusIndication)`
- [x] Map status to predefined colors

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 4.4: Implement LED task

**File:** `firmware/src/components/led.rs`

- [x] Create `#[embassy_executor::task] async fn led_task(...)`
- [x] Accept `&'static ComponentRegistry` and `LedHandle`
- [x] Implement boot color sequence (R→G→B→W)
- [x] Accept commands via Embassy channel

**Validation:**
```bash
cargo build -p smart-lock
# Connect LED to IO2, flash, verify boot sequence
```

### Task 4.5: Implement LED fallback

**File:** `firmware/src/components/led.rs`

- [x] Create `show_status_with_fallback(registry, status)` function
- [x] Check `registry.is_available(ComponentId::Led)`
- [x] If available, call LED task channel
- [x] If unavailable, log status to console

**Validation:**
```bash
cargo build -p smart-lock
# Boot without LED connected, verify console shows status logs
```

### Task 4.6: Integrate LED in main.rs

**File:** `firmware/src/bin/main.rs`

- [x] Import LED module
- [x] Call `probe_led(io.pins.gpio2)` after registry init
- [x] If probe succeeds, mark LED available in registry
- [x] Spawn `led_task` with registry reference and handle
- [x] Run boot color sequence
- [x] Log LED detection status

**Validation:**
```bash
cargo build -p smart-lock
# Flash and verify LED boot sequence or fallback log
```

---

## Task Group 5: Integration & Polish

### Task 5.1: Add component detection summary log

**File:** `firmware/src/bin/main.rs`

- [x] After all probes complete, log summary
- [x] Format: `info!("Detected components: Button={}, LED={}", ...)`
- [x] Use registry.status() to generate summary

**Validation:**
```bash
cargo build -p smart-lock
# Verify summary appears in RTT output
```

### Task 5.2: Update main loop with status indication

**File:** `firmware/src/bin/main.rs`

- [x] Show lock state via LED (green=unlocked, red=locked)
- [x] Log state changes

**Note:** Currently using timed toggle for demonstration. Button-triggered toggle deferred to Phase 2 when event system is added.

**Validation:**
```bash
cargo build -p smart-lock
# Verify LED changes color (or logs if no LED)
```

### Task 5.3: Clean up imports and warnings

- [x] Run `cargo clippy -p smart-lock-core`
- [x] Run `cargo clippy -p smart-lock`
- [x] Fix any warnings
- [x] Ensure no `#[allow(unused)]` on production code

**Validation:**
```bash
cargo clippy -p smart-lock-core -- -D warnings
cargo clippy -p smart-lock -- -D warnings
```

---

## Task Group 6: Testing

### Task 6.1: Unit tests for smart-lock-core

**File:** `smart-lock-core/src/component.rs`, `smart-lock-core/src/protocol.rs`

- [x] Test `ComponentId` discriminant values
- [x] Test `ComponentStatus::default()` all false
- [x] Test `ComponentStatus::is_available()`
- [x] Test `Response::Status` construction
- [x] Test `ErrorCode` variants

**Validation:**
```bash
cd smart-lock-core && cargo test
```

### Task 6.2: Wokwi simulation config

**Files:** `firmware/wokwi.toml`, `firmware/diagram.json`

- [x] Create Wokwi project config for ESP32-C6
- [x] Add button on IO0
- [x] Add WS2812B LED on IO2
- [ ] Test boot sequence in simulator

**Validation:**
```bash
# Run Wokwi simulation, verify component detection
```

### Task 6.3: Real hardware test

**Manual testing on ESP32-C6-DevKitC-1:**

- [x] Flash firmware
- [ ] Verify RTT log shows component detection
- [ ] Press button, verify log output
- [ ] Connect WS2812B to IO2, reflash
- [ ] Verify boot color sequence
- [ ] Press button, verify LED color change

Additional verified path outside this checklist's original LED-focused acceptance criteria:

- [x] Press GPIO0 button and verify GPIO22 servo lock/unlock actuation

---

## Parallelization Notes

The following can be done in parallel:
- Task Group 1 (shared types) ↔ Task Group 2 (registry framework)
- Task Group 3 (button) ↔ Task Group 4 (LED) after Group 2 complete
- Task 6.1 (unit tests) can start as soon as Group 1 completes

Sequential dependencies:
- Group 2 → Group 3, Group 4 (need registry first)
- Group 3, Group 4 → Group 5 (need both components)
- All groups → Group 6.2, 6.3 (integration testing)

---

## Completion Checklist

- [x] All unit tests pass (`cargo test -p smart-lock-core`)
- [x] Firmware compiles without warnings (`cargo clippy -p smart-lock`)
- [x] Firmware boots on real hardware
- [ ] Button press detected and logged
- [ ] LED shows boot sequence (when connected)
- [ ] Console fallback works (when LED disconnected)
- [x] Component summary logged at boot
- [x] RTT output is clear and informative
