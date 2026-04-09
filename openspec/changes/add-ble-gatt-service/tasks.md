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

- [ ] Add `bleps` crate for async BLE GATT server
- [ ] Add `serde-json-core` for no_std JSON serialization
- [ ] Verify dependencies compile with existing crates

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 1.2: Add serde derives to smart-lock-core types

**File:** `smart-lock-core/src/component.rs`, `smart-lock-core/src/protocol.rs`, `smart-lock-core/src/lock_state.rs`

- [ ] Add `serde` dependency to `smart-lock-core/Cargo.toml` (with `derive` feature)
- [ ] Add `#[derive(Serialize, Deserialize)]` to `ComponentStatus`
- [ ] Add `#[derive(Serialize, Deserialize)]` to `LockState`
- [ ] Add `#[derive(Serialize, Deserialize)]` to `Command`
- [ ] Add `#[derive(Serialize, Deserialize)]` to `Response`
- [ ] Add `#[derive(Serialize, Deserialize)]` to `ErrorCode`
- [ ] Use `#[serde(rename = "...")]` for compact JSON field names

**Validation:**
```bash
cd smart-lock-core && cargo test
cargo build -p smart-lock
```

### Task 1.3: Extend Command enum with Lock/Unlock

**File:** `smart-lock-core/src/protocol.rs`

- [ ] Add `Lock` variant to `Command` enum
- [ ] Add `Unlock` variant to `Command` enum
- [ ] Add `SetLedColor { r: u8, g: u8, b: u8 }` variant to `Command` enum
- [ ] Update tests for new variants

**Validation:**
```bash
cd smart-lock-core && cargo test
```

### Task 1.4: Add BLE constants module

**File:** `smart-lock-core/src/ble.rs`

- [ ] Create new module `ble.rs`
- [ ] Define `SERVICE_UUID` constant
- [ ] Define `STATUS_CHAR_UUID` constant
- [ ] Define `COMMAND_CHAR_UUID` constant
- [ ] Define `RESPONSE_CHAR_UUID` constant
- [ ] Define `LOGS_CHAR_UUID` constant
- [ ] Export from `lib.rs`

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

- [ ] Create `firmware/src/ble/` directory
- [ ] Create `mod.rs` with submodule declarations
- [ ] Create empty `gatt.rs` with placeholder
- [ ] Create empty `advertising.rs` with placeholder
- [ ] Create empty `commands.rs` with placeholder
- [ ] Export `ble` module from `firmware/src/lib.rs`

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 2.2: Implement BLE advertising

**File:** `firmware/src/ble/advertising.rs`

- [ ] Create `start_advertising(connector, device_name)` function
- [ ] Configure advertisement data with service UUID
- [ ] Set scan response with device name "SmartLock-XXXX"
- [ ] Derive device name suffix from MAC address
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

- [ ] Define GATT attribute table with 4 characteristics
- [ ] Implement Status characteristic (Read, Notify)
- [ ] Implement Command characteristic (Write)
- [ ] Implement Response characteristic (Read, Notify)
- [ ] Implement Logs characteristic (Notify)
- [ ] Add Client Characteristic Configuration Descriptors (CCCD) for notifications

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 3.2: Implement characteristic read handlers

**File:** `firmware/src/ble/gatt.rs`

- [ ] Create `read_status(registry) -> heapless::String<256>` function
- [ ] Serialize ComponentStatus and LockState to JSON
- [ ] Create `read_response() -> heapless::String<256>` function
- [ ] Return cached last response

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 3.3: Implement command write handler

**File:** `firmware/src/ble/commands.rs`

- [ ] Create `handle_command(json: &[u8], registry) -> Response` function
- [ ] Deserialize JSON to Command enum
- [ ] Match command variants:
  - `GetStatus` → Return current status
  - `Lock` → Send to servo channel, return Ok/Error
  - `Unlock` → Send to servo channel, return Ok/Error
  - `SetLedColor` → Send to LED channel, return Ok/Error
- [ ] Handle deserialization errors with InvalidParameter response

**Validation:**
```bash
cargo build -p smart-lock
```

---

## Task Group 4: BLE Task & Integration

### Task 4.1: Create BLE GATT task

**File:** `firmware/src/ble/gatt.rs`

- [ ] Create `#[embassy_executor::task] async fn ble_gatt_task(...)`
- [ ] Accept BleConnector and &'static ComponentRegistry
- [ ] Start advertising
- [ ] Handle connection events
- [ ] Process GATT read/write requests
- [ ] Send notifications on state changes

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 4.2: Implement notification channels

**File:** `firmware/src/ble/gatt.rs`

- [ ] Create static channel for status updates
- [ ] Create function `notify_status_change()` callable from other modules
- [ ] Track CCCD subscription state per characteristic
- [ ] Only send notifications when client is subscribed

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 4.3: Integrate BLE task in main.rs

**File:** `firmware/src/bin/main.rs`

- [ ] Import BLE module
- [ ] Create BleConnector (already exists, refactor to pass to task)
- [ ] Spawn `ble_gatt_task` after component probing
- [ ] Log BLE initialization status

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
- [ ] Wire button long-press to trigger disconnect
- [ ] Resume advertising after forced disconnect

**Validation:**
```bash
cargo build -p smart-lock
# Test: Connect with phone, hold button 3s, verify disconnect
```

### Task 5.2: Implement idle connection timeout

**File:** `firmware/src/ble/gatt.rs`

- [ ] Track last activity timestamp
- [ ] Update timestamp on any GATT operation
- [ ] Check for 5-minute idle timeout in task loop
- [ ] Disconnect and resume advertising on timeout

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
- [ ] Hook into defmt output (or create parallel log sink)
- [ ] Send log lines to Logs characteristic when subscribed
- [ ] Rate-limit notifications to prevent flooding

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

- [ ] Test Command serialization/deserialization round-trip
- [ ] Test Response serialization
- [ ] Test edge cases (empty fields, max-length strings)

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

- [ ] Check if Wokwi supports BLE simulation
- [ ] If not, document limitation
- [ ] Focus hardware testing for BLE features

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

- [ ] All unit tests pass (`cargo test -p smart-lock-core`)
- [ ] Firmware compiles without warnings (`cargo clippy -p smart-lock`)
- [ ] Device advertises over BLE with correct name
- [ ] Service and characteristics discoverable
- [ ] GetStatus command returns valid JSON
- [ ] Lock/Unlock commands work (with and without servo)
- [ ] Status notifications work on state change
- [ ] Connection override via button works
- [ ] Idle timeout disconnects inactive clients
- [ ] No regressions in existing component detection
