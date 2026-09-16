# Change: Add BLE GATT Service for Device Communication

**Change ID:** `add-ble-gatt-service`

## Why

The smart lock firmware has component detection and hardware abstraction (Phase 1 complete), but lacks a communication interface for the companion app. BLE GATT is the primary configuration interface per `project.md`, enabling device discovery, status queries, command execution, and real-time notifications without requiring WiFi setup.

## What Changes

### Firmware
- Add BLE GATT server using `bleps` crate (async BLE stack for ESP32)
- Implement custom service with UUID `12345678-1234-1234-1234-123456789abc`
- Add four characteristics:
  - **Status** (Read, Notify): Current component status and lock state
  - **Command** (Write): Accept JSON commands from companion app
  - **Response** (Read, Notify): Return JSON responses to commands
  - **Logs** (Notify): Stream defmt log messages in real-time
- Implement `GetStatus` command handler using existing `smart-lock-core` types
- Add lock/unlock command handling with servo integration
- Advertise device with name "SmartLock-XXXX" (last 4 hex of MAC)

### Shared Types (smart-lock-core)
- Add serde serialization support (with `heapless` for no_std JSON)
- Extend `Command` enum with `Lock`, `Unlock`, `SetLedColor` variants
- Add BLE-specific constants (UUIDs, characteristic handles)

## Impact

- **Affected specs:** Creates new `firmware-ble-gatt` capability
- **Affected code:**
  - `firmware/src/ble/` (new module)
  - `firmware/src/bin/main.rs` (spawn BLE task)
  - `smart-lock-core/src/protocol.rs` (extend commands)
  - `firmware/Cargo.toml` (add dependencies)
- **Dependencies:** `bleps`, `serde`, `serde-json-core` (heapless JSON)
- **Breaking changes:** None (additive)

## Success Criteria

1. Device advertises over BLE and is discoverable
2. Companion app can connect and read component status
3. Lock/unlock commands work via BLE characteristic writes
4. Status changes trigger notifications to connected clients
5. No regressions in existing component detection

## Open Questions

> **Security limitation:** The approved Phase 2 service does not authenticate or pair BLE
> peers. Lock, unlock, and LED writes are therefore development-only and MUST NOT be enabled
> on a deployed lock until a later security change adds authenticated authorization.

1. Should we support multiple simultaneous BLE connections, or single-connection mode?
   - **Recommendation:** Single connection for simplicity (security + resource constraints)
2. Should log streaming be opt-in (characteristic subscription) or always-on?
   - **Recommendation:** Opt-in via Notify subscription to conserve bandwidth
