# Tasks: Add WiFi HTTP API

**Change ID:** `add-wifi-http-api`

## Overview

Implementation tasks for WiFi HTTP API enabling REST-based communication alongside BLE. Tasks are ordered for incremental delivery with validation at each step.

## Prerequisites

- [ ] BLE GATT service implementation complete (`add-ble-gatt-service`)
- [x] WiFi controller initialized (`esp-radio` WiFi setup in main.rs)
- [x] Component registry operational
- [x] smart-lock-core command/response types defined

---

## Task Group 1: Research & Dependencies

### Task 1.1: Evaluate HTTP server options for ESP32-C6

**Research:**

- [ ] Evaluate `picoserve` for Embassy compatibility
- [ ] Check `smoltcp` raw HTTP implementation options
- [ ] Verify chosen solution works with esp-radio WiFi
- [ ] Document memory footprint and trade-offs

**Validation:**
```bash
# Create test project to validate HTTP server choice
cargo add picoserve  # or alternative
cargo build -p smart-lock
```

### Task 1.2: Add WiFi and HTTP dependencies

**File:** `firmware/Cargo.toml`

- [ ] Add HTTP server crate (picoserve or alternative)
- [ ] Add `embedded-storage` for flash persistence
- [ ] Add `esp-storage` for ESP32 NVS access (if needed)
- [ ] Verify dependencies compile

**Validation:**
```bash
cargo build -p smart-lock
```

---

## Task Group 2: Shared Types

### Task 2.1: Add WiFi configuration types

**File:** `smart-lock-core/src/wifi.rs`

- [ ] Create `WifiConfig` struct (ssid, password, as heapless strings)
- [ ] Create `WifiStatus` enum (Disconnected, Connecting, Connected, SoftAP)
- [ ] Add serde derives for JSON serialization
- [ ] Export from `lib.rs`

**Validation:**
```bash
cd smart-lock-core && cargo test
```

### Task 2.2: Extend Command enum for WiFi operations

**File:** `smart-lock-core/src/protocol.rs`

- [ ] Add `ConfigureWifi { ssid: String, password: String }` variant
- [ ] Add `GetWifiStatus` variant
- [ ] Update Response enum if needed
- [ ] Add unit tests

**Validation:**
```bash
cd smart-lock-core && cargo test
```

### Task 2.3: Extend ComponentStatus with WiFi state

**File:** `smart-lock-core/src/component.rs`

- [ ] Add `wifi: WifiStatus` field to `ComponentStatus`
- [ ] Update default implementation
- [ ] Add serialization support

**Validation:**
```bash
cd smart-lock-core && cargo test
cargo build -p smart-lock
```

---

## Task Group 3: Non-Volatile Storage

### Task 3.1: Create storage module

**Files:**
- `firmware/src/storage/mod.rs`
- `firmware/src/storage/nvs.rs`

- [ ] Create storage module structure
- [ ] Implement NVS wrapper for ESP32 flash
- [ ] Add `save_wifi_config(config: WifiConfig)` function
- [ ] Add `load_wifi_config() -> Option<WifiConfig>` function
- [ ] Handle corrupted/missing data gracefully

**Validation:**
```bash
cargo build -p smart-lock
# Test: Flash device, save config, reboot, verify config loads
```

### Task 3.2: Integrate storage with component registry

**File:** `firmware/src/components/mod.rs`

- [ ] Add method to registry for WiFi config persistence
- [ ] Load saved config on boot
- [ ] Expose loaded config to WiFi task

**Validation:**
```bash
cargo build -p smart-lock
```

---

## Task Group 4: WiFi Module

### Task 4.1: Create WiFi module skeleton

**Files:**
- `firmware/src/wifi/mod.rs`
- `firmware/src/wifi/config.rs`
- `firmware/src/wifi/softap.rs`
- `firmware/src/wifi/station.rs`

- [ ] Create `firmware/src/wifi/` directory
- [ ] Create `mod.rs` with submodule declarations
- [ ] Create placeholder files for each submodule
- [ ] Export from `firmware/src/lib.rs`

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 4.2: Implement Soft-AP mode

**File:** `firmware/src/wifi/softap.rs`

- [ ] Create `start_softap(ssid: &str)` function
- [ ] Configure AP with SSID "SmartLock-XXXX-Setup"
- [ ] Set IP address to 192.168.4.1
- [ ] Enable DHCP server for clients
- [ ] Return handle for stopping AP

**Validation:**
```bash
cargo build -p smart-lock
# Test: Flash and connect phone to Soft-AP network
```

### Task 4.3: Implement Station mode

**File:** `firmware/src/wifi/station.rs`

- [ ] Create `connect_station(config: &WifiConfig)` function
- [ ] Implement connection with retry logic
- [ ] Handle connection failures gracefully
- [ ] Emit WiFi status changes to registry
- [ ] Return connected IP address

**Validation:**
```bash
cargo build -p smart-lock
# Test: Configure WiFi, verify connection to router
```

### Task 4.4: Implement WiFi state machine

**File:** `firmware/src/wifi/mod.rs`

- [ ] Create `#[embassy_executor::task] async fn wifi_task(...)`
- [ ] Check for saved credentials on startup
- [ ] Start Soft-AP if no credentials, else connect STA
- [ ] Handle reconnection on disconnect
- [ ] Process WiFi configuration commands
- [ ] Implement fallback to Soft-AP after N failed STA attempts

**Validation:**
```bash
cargo build -p smart-lock
# Test: Full boot sequence with/without saved credentials
```

---

## Task Group 5: HTTP Server

### Task 5.1: Create HTTP module skeleton

**Files:**
- `firmware/src/http/mod.rs`
- `firmware/src/http/server.rs`
- `firmware/src/http/routes.rs`
- `firmware/src/http/handlers.rs`

- [ ] Create `firmware/src/http/` directory
- [ ] Create module structure
- [ ] Export from `firmware/src/lib.rs`

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 5.2: Implement HTTP server core

**File:** `firmware/src/http/server.rs`

- [ ] Create HTTP server using chosen library
- [ ] Bind to port 80
- [ ] Configure max connections (2-4)
- [ ] Implement request routing to handlers

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 5.3: Implement health endpoint

**File:** `firmware/src/http/handlers.rs`

- [ ] Implement `GET /api/health` handler
- [ ] Return `{"status": "ok", "version": "..."}`
- [ ] Test with curl

**Validation:**
```bash
cargo build -p smart-lock
# Test: curl http://192.168.4.1/api/health
```

### Task 5.4: Implement status endpoint

**File:** `firmware/src/http/handlers.rs`

- [ ] Implement `GET /api/status` handler
- [ ] Reuse BLE `GetStatus` command logic
- [ ] Return JSON matching BLE response format

**Validation:**
```bash
cargo build -p smart-lock
# Test: curl http://192.168.4.1/api/status
```

### Task 5.5: Implement lock/unlock endpoints

**File:** `firmware/src/http/handlers.rs`

- [ ] Implement `POST /api/lock` handler
- [ ] Implement `POST /api/unlock` handler
- [ ] Reuse existing servo control logic
- [ ] Return success/error response

**Validation:**
```bash
cargo build -p smart-lock
# Test: curl -X POST http://192.168.4.1/api/lock
```

### Task 5.6: Implement WiFi configuration endpoint

**File:** `firmware/src/http/handlers.rs`

- [ ] Implement `POST /api/wifi/config` handler
- [ ] Parse JSON body with ssid and password
- [ ] Save credentials via storage module
- [ ] Trigger reconnect/mode switch
- [ ] Return success response

**Validation:**
```bash
cargo build -p smart-lock
# Test: curl -X POST -d '{"ssid":"MyNetwork","password":"secret"}' \
#       http://192.168.4.1/api/wifi/config
```

### Task 5.7: Implement servo calibration endpoints

**File:** `firmware/src/http/handlers.rs`

- [ ] Implement `POST /api/servo/angle` handler (takes `{"angle": 90}`)
- [ ] Implement `POST /api/servo/calibrate` handler (takes `{"locked": 45, "unlocked": 145}`)
- [ ] Reuse servo control logic
- [ ] Return success/error response

**Validation:**
```bash
cargo build -p smart-lock
# Test: curl -X POST -d '{"angle":90}' http://192.168.4.1/api/servo/angle
```

### Task 5.8: Implement LED color endpoint

**File:** `firmware/src/http/handlers.rs`

- [ ] Implement `POST /api/led/color` handler
- [ ] Parse JSON body with r, g, b values
- [ ] Reuse LED control logic
- [ ] Return success/error response

**Validation:**
```bash
cargo build -p smart-lock
# Test: curl -X POST -d '{"r":255,"g":0,"b":0}' http://192.168.4.1/api/led/color
```

---

## Task Group 6: Integration

### Task 6.1: Create HTTP task

**File:** `firmware/src/http/mod.rs`

- [ ] Create `#[embassy_executor::task] async fn http_task(...)`
- [ ] Accept WiFi interface and registry reference
- [ ] Start HTTP server when WiFi is connected
- [ ] Handle server errors gracefully

**Validation:**
```bash
cargo build -p smart-lock
```

### Task 6.2: Integrate WiFi/HTTP tasks in main.rs

**File:** `firmware/src/bin/main.rs`

- [ ] Import WiFi and HTTP modules
- [ ] Load saved WiFi config from storage
- [ ] Spawn `wifi_task` after component probing
- [ ] Spawn `http_task` after WiFi connected
- [ ] Log WiFi/HTTP initialization status

**Validation:**
```bash
cargo build -p smart-lock
# Flash and verify WiFi + HTTP starts
```

### Task 6.3: Coordinate BLE and WiFi coexistence

**File:** `firmware/src/bin/main.rs`

- [ ] Verify BLE and WiFi can run simultaneously
- [ ] Test command handling from both interfaces concurrently
- [ ] Ensure no deadlocks in shared state access
- [ ] Log any coexistence issues

**Validation:**
```bash
cargo build -p smart-lock
# Test: Connect via BLE AND WiFi simultaneously, send commands
```

---

## Task Group 7: Testing & Validation

### Task 7.1: Unit tests for WiFi types

**File:** `smart-lock-core/src/wifi.rs`

- [ ] Test WifiConfig serialization/deserialization
- [ ] Test WifiStatus enum values
- [ ] Test edge cases (empty SSID, long password)

**Validation:**
```bash
cd smart-lock-core && cargo test
```

### Task 7.2: Integration testing with curl/Postman

**Manual testing:**

- [ ] Verify Soft-AP mode starts with correct SSID
- [ ] Connect phone to Soft-AP, verify DHCP
- [ ] Test `GET /api/health` returns valid JSON
- [ ] Test `GET /api/status` returns component status
- [ ] Test `POST /api/lock` locks the servo
- [ ] Test `POST /api/unlock` unlocks the servo
- [ ] Test `POST /api/wifi/config` saves credentials
- [ ] Verify device reconnects in STA mode after config
- [ ] Test all endpoints in STA mode
- [ ] Test BLE + WiFi concurrent commands

### Task 7.3: Error handling tests

**Manual testing:**

- [ ] Send malformed JSON, verify error response
- [ ] Send request to unknown endpoint, verify 404
- [ ] Disconnect WiFi mid-request, verify graceful handling
- [ ] Fill request buffer, verify no crash
- [ ] Test with invalid WiFi credentials

---

## Parallelization Notes

The following can be done in parallel:
- Task Group 2 (shared types) ↔ Task Group 3 (storage) ↔ Task Group 4.1 (module skeleton)
- Task 5.3-5.8 (handlers) can be parallelized after 5.1-5.2 complete

Sequential dependencies:
- Group 1 → All others (need HTTP library decision)
- Group 2 → Group 5 (need types for JSON)
- Group 3 → Group 4.4 (need storage for credential loading)
- Group 4 → Group 5, 6 (need WiFi running for HTTP)
- All groups → Group 7 (integration testing last)

---

## Completion Checklist

- [ ] All unit tests pass (`cargo test -p smart-lock-core`)
- [ ] Firmware compiles without warnings (`cargo clippy -p smart-lock`)
- [ ] Device starts in Soft-AP mode (no saved credentials)
- [ ] All HTTP endpoints return valid JSON
- [ ] WiFi credentials save to flash and persist across reboots
- [ ] Device connects to user's WiFi after configuration
- [ ] Lock/unlock commands work via HTTP
- [ ] Servo calibration endpoints work
- [ ] LED color endpoint works
- [ ] BLE and WiFi coexist without issues
- [ ] Error handling works for malformed requests
- [ ] No regressions in existing BLE functionality
