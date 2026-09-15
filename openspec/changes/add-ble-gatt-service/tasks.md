# Tasks: Add BLE GATT Service

**Change ID:** `add-ble-gatt-service`

## Overview

Implementation tasks for BLE GATT server enabling companion app communication. Tasks are ordered for incremental delivery with validation at each step.

## Prerequisites

- [x] ESP32-C6 firmware boots with Embassy runtime
- [x] BLE connector initialized (`esp-radio` BLE setup in main.rs)
- [x] Component registry operational
- [x] smart-lock-core command/response types defined
- [x] Physical button module working (for connection override)

---

## Task Group 1: Dependencies & Shared Types

### Task 1.1: Add BLE and serialization dependencies

**File:** `firmware/Cargo.toml`

- [x] Add `bleps` crate for async BLE GATT server
- [x] Add `serde-json-core` for no_std JSON serialization
- [x] Verify dependencies compile with existing crates

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 1.2: Add serde derives to smart-lock-core types

**File:** `smart-lock-core/src/component.rs`, `smart-lock-core/src/protocol.rs`, `smart-lock-core/src/lock_state.rs`

- [x] Add optional `serde` support to `smart-lock-core/Cargo.toml`
- [x] Add serialization support to status/lock/command/response/error wire types
- [x] Use a strict, no-allocation command wire parser and compact tagged response format

**Validation:**
```bash
cd smart-lock-core && cargo test
cargo build -p smart-lock
```

### Task 1.3: Extend Command enum with Lock/Unlock

**File:** `smart-lock-core/src/protocol.rs`

- [x] Add `Lock` variant to `Command` enum
- [x] Add `Unlock` variant to `Command` enum
- [x] Add `SetLedColor { r: u8, g: u8, b: u8 }` variant to `Command` enum
- [x] Update tests for new variants

**Validation:**
```bash
cd smart-lock-core && cargo test
```

### Task 1.4: Add BLE constants module

**File:** `smart-lock-core/src/ble.rs`

- [x] Create new module `ble.rs`
- [x] Define `SERVICE_UUID` constant
- [x] Define `STATUS_CHAR_UUID` constant
- [x] Define `COMMAND_CHAR_UUID` constant
- [x] Define `RESPONSE_CHAR_UUID` constant
- [x] Define `LOGS_CHAR_UUID` constant
- [x] Export from `lib.rs`

**Validation:**
```bash
cd smart-lock-core && cargo test
cargo build -p smart-lock
```

---

## Task Group 2: BLE Module Structure

### Task 2.1: Create BLE module skeleton

**Files:**
- `firmware/src/ble/mod.rs`
- `firmware/src/ble/gatt.rs`
- `firmware/src/ble/advertising.rs`
- `firmware/src/ble/commands.rs`

- [x] Create `firmware/src/ble/` directory
- [x] Create `mod.rs` with submodule declarations
- [x] Create and implement `gatt.rs`
- [x] Create and implement `advertising.rs`
- [x] Create and implement `commands.rs`
- [x] Export `ble` module from `firmware/src/lib.rs`

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 2.2: Implement BLE advertising

**File:** `firmware/src/ble/advertising.rs`

- [x] Create advertising setup function
- [x] Configure advertisement data with service UUID
- [x] Set scan response with device name "SmartLock-XXXX"
- [x] Derive device name suffix from MAC address
- [ ] Return handle for stopping advertising

**Validation:**
```bash
cargo build -p smart-lock
# Test: Flash and verify advertising with nRF Connect app
```

---

## Task Group 3: GATT Server Implementation

### Task 3.1: Define GATT service and characteristics

**File:** `firmware/src/ble/gatt.rs`

- [x] Define GATT attribute table with 4 characteristics
- [x] Implement Status characteristic (Read, Notify)
- [x] Implement Command characteristic (Write)
- [x] Implement Response characteristic (Read, Notify)
- [x] Implement Logs characteristic (Notify)
- [x] Add Client Characteristic Configuration Descriptors (CCCD) for notifications

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 3.2: Implement characteristic read handlers

**File:** `firmware/src/ble/gatt.rs`

- [x] Create bounded, offset-aware status read handler
- [x] Serialize ComponentStatus and LockState to JSON
- [x] Create bounded, offset-aware response read handler
- [x] Return cached last response

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 3.3: Implement command write handler

**File:** `firmware/src/ble/commands.rs`

- [x] Create `handle_command(json: &[u8], registry) -> Response` function
- [x] Strictly decode JSON into validated commands
- [x] Match command variants:
  - `GetStatus` → Return current status
  - `Lock` → Send to servo channel, return Ok/Error
  - `Unlock` → Send to servo channel, return Ok/Error
  - `SetLedColor` → Send to LED channel, return Ok/Error
- [x] Handle deserialization errors with InvalidParameter response

**Validation:**
```bash
cargo build -p smart-lock
```

---

## Task Group 4: BLE Task & Integration

### Task 4.1: Create BLE GATT task

**File:** `firmware/src/ble/gatt.rs`

- [x] Create `#[embassy_executor::task] async fn ble_gatt_task(...)`
- [x] Accept BleConnector and &'static ComponentRegistry
- [x] Start advertising
- [x] Handle connection events
- [x] Process GATT read/write requests
- [x] Send notifications on state changes

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 4.2: Implement notification channels

**File:** `firmware/src/ble/gatt.rs`

- [ ] Create static channel for status updates
- [ ] Create function `notify_status_change()` callable from other modules
- [x] Track CCCD subscription state per characteristic
- [x] Only send notifications when client is subscribed

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 4.3: Integrate BLE task in main.rs

**File:** `firmware/src/bin/main.rs`

- [x] Import BLE module
- [x] Create BleConnector and pass it to the task
- [x] Spawn `ble_gatt_task` after component probing
- [x] Log BLE initialization status

**Validation:**
```bash
cargo build -p smart-lock
# Flash and verify BLE advertising starts
```

---

## Task Group 5: Connection Management

### Task 5.1: Implement connection override via button

**File:** `firmware/src/components/button.rs`, `firmware/src/ble/gatt.rs`

- [ ] Add `BleDisconnect` event type to button long-press handler
- [ ] Create `disconnect_current_client()` function in BLE module
- [x] Wire button long-press signal to trigger disconnect
- [x] Resume advertising after forced disconnect

**Validation:**
```bash
cargo build -p smart-lock
# Test: Connect with phone, hold button 3s, verify disconnect
```

### Task 5.2: Implement idle connection timeout

**File:** `firmware/src/ble/gatt.rs`

- [x] Track last activity timestamp
- [ ] Update timestamp on any GATT operation
- [x] Check for 5-minute idle timeout in task loop
- [x] Disconnect and resume advertising on timeout

**Validation:**
```bash
cargo build -p smart-lock
# Test: Connect and leave idle, verify disconnect after 5 min
```

---

## Task Group 6: Log Streaming (Optional Enhancement)

### Task 6.1: Implement log streaming

**File:** `firmware/src/ble/gatt.rs`

- [ ] Create ring buffer for recent log messages
- [x] Create a parallel bounded UTF-8 diagnostic sink (raw defmt frames are not text)
- [x] Send selected diagnostic lines to Logs only when subscribed
- [x] Bound queued diagnostics and notification cadence to prevent flooding

**Note:** This is a nice-to-have. Can be deferred if time-constrained.

**Validation:**
```bash
cargo build -p smart-lock
# Test: Subscribe to Logs, trigger events, verify logs received
```

---

## Task Group 7: Testing & Validation

### Task 7.1: Unit tests for JSON serialization

**File:** `smart-lock-core/src/protocol.rs`

- [x] Test strict command decoding for all variants
- [x] Test Response serialization
- [x] Test malformed, extra, missing, oversize, queue, offset, and MTU edge cases

**Validation:**
```bash
cd smart-lock-core && cargo test
```

### Task 7.2: Integration testing with nRF Connect

**Manual testing:**

- [ ] Verify device appears in BLE scan with correct name
- [ ] Connect and discover service
- [ ] Read Status characteristic, verify JSON format
- [ ] Write Lock command, verify servo moves (if connected)
- [ ] Write Unlock command, verify servo moves
- [ ] Subscribe to Status notifications, change lock state, verify notification
- [ ] Test connection override with button long-press
- [ ] Test idle timeout (wait 5 minutes)

### Task 7.3: Update Wokwi simulation (if supported)

**File:** `firmware/diagram.json`

- [x] Check if Wokwi supports BLE simulation
- [x] Document the physical-hardware BLE validation limitation
- [x] Focus hardware testing for BLE features

---

## Parallelization Notes

The following can be done in parallel:
- Task Group 1 (shared types) ↔ Task Group 2 (module structure)
- Task 3.1 (GATT definition) ↔ Task 3.2/3.3 (handlers) after structure exists
- Task Group 6 (logs) is optional and independent

Sequential dependencies:
- Group 1 → Group 3 (need serde derives for JSON)
- Group 2 → Group 3, 4 (need module structure first)
- Group 3, 4 → Group 5 (need working GATT before connection management)
- All groups → Group 7 (integration testing last)

---

## Completion Checklist

- [x] All unit tests pass (`cargo test -p smart-lock-core --features protocol`)
- [x] Firmware compiles without warnings (`cargo clippy --release -- -D warnings`)
- [ ] Device advertises over BLE with correct name
- [ ] Service and characteristics discoverable
- [ ] GetStatus command returns valid JSON
- [ ] Lock/Unlock commands work (with and without servo)
- [ ] Status notifications work on state change
- [ ] Connection override via button works
- [ ] Idle timeout disconnects inactive clients
- [ ] No regressions in existing component detection
