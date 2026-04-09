# Design: BLE GATT Service Architecture

## Context

The ESP32-C6 firmware needs a BLE GATT server to communicate with the companion app. This is the primary configuration interface before WiFi is configured. The implementation must:
- Work within no_std constraints (limited heap, no dynamic allocation in hot paths)
- Coexist with WiFi and Thread radios (already initialized in main.rs)
- Integrate with existing Embassy async runtime
- Use existing component registry and command types

## Goals / Non-Goals

### Goals
- Implement minimal viable BLE GATT server for device discovery and configuration
- Support status queries and lock/unlock commands
- Enable real-time status notifications
- Maintain <100ms response latency for commands

### Non-Goals
- Full Apple Home Key protocol (Phase 6)
- OTA firmware updates over BLE (Phase 9)
- Multiple simultaneous BLE connections
- BLE mesh networking

## Decisions

### Decision 1: Use `bleps` for BLE Stack

**Choice:** Use `bleps` crate (async BLE for ESP32)

**Rationale:**
- Already listed in `project.md` tech stack
- Native async/await support compatible with Embassy
- Designed for ESP32 with `esp-radio` integration
- Supports GATT server role with custom services

**Alternatives Considered:**
- Raw `esp-radio` BLE APIs: Lower-level, more code to write
- `esp-idf` BLE bindings: Requires IDF runtime, conflicts with pure Embassy approach

### Decision 2: Single Custom GATT Service

**Choice:** One service with four characteristics

```
Service: 12345678-1234-1234-1234-123456789abc
├── Status Characteristic (UUID: 12345678-1234-1234-1234-123456789001)
│   ├── Properties: Read, Notify
│   └── Value: JSON-encoded ComponentStatus + LockState
├── Command Characteristic (UUID: 12345678-1234-1234-1234-123456789002)
│   ├── Properties: Write
│   └── Value: JSON-encoded Command
├── Response Characteristic (UUID: 12345678-1234-1234-1234-123456789003)
│   ├── Properties: Read, Notify
│   └── Value: JSON-encoded Response
└── Logs Characteristic (UUID: 12345678-1234-1234-1234-123456789004)
    ├── Properties: Notify
    └── Value: UTF-8 log lines (defmt formatted)
```

**Rationale:**
- Clean separation of concerns
- Status separate from Response for clear semantics
- Logs are optional (only sent when subscribed)
- Matches protocol defined in `project.md`

### Decision 3: JSON Protocol with `serde-json-core`

**Choice:** Use `serde-json-core` for no_std JSON serialization

**Rationale:**
- Works with `heapless` types (no dynamic allocation)
- Compatible with existing `Command` and `Response` enums
- Human-readable for debugging
- Simple integration with companion app (standard JSON)

**Constraints:**
- Maximum message size limited to characteristic MTU (~512 bytes)
- Use `heapless::String<256>` for serialization buffers

### Decision 4: Embassy Channel for Command Dispatch

**Choice:** Use `embassy_sync::channel` for BLE → component communication

```
┌─────────────────┐     ┌──────────────────┐     ┌─────────────────┐
│   BLE GATT      │────▶│  Command Router  │────▶│  Servo Task     │
│   Task          │     │  (match Command) │     │  LED Task       │
└─────────────────┘     └──────────────────┘     │  etc.           │
                                                 └─────────────────┘
```

**Rationale:**
- Decouples BLE handling from component logic
- Reuses existing component channels (SERVO_CHANNEL, LED_CHANNEL)
- Async-friendly, non-blocking

### Decision 5: Single Connection Mode

**Choice:** Accept only one BLE connection at a time

**Rationale:**
- Simpler security model (one authorized device)
- Lower memory usage (connection contexts)
- Sufficient for companion app use case
- Can be extended later if needed

## Architecture

### Module Structure

```
firmware/src/
├── ble/
│   ├── mod.rs           # Module exports
│   ├── gatt.rs          # GATT service definition
│   ├── commands.rs      # Command handler
│   └── advertising.rs   # BLE advertising configuration
├── components/
│   └── (existing)
└── bin/main.rs          # Spawn BLE task
```

### Data Flow

```
1. Companion app writes to Command characteristic
2. BLE task receives write event
3. Deserialize JSON to Command enum
4. Route to appropriate handler:
   - GetStatus → Read registry, serialize Response
   - Lock/Unlock → Send to SERVO_CHANNEL
   - SetLedColor → Send to LED_CHANNEL
5. Write Response to Response characteristic
6. Notify subscribed clients
```

### Task Integration

```rust
// In main.rs after component initialization
let ble_connector = BleConnector::new(&radio_init, peripherals.BT, Default::default());
spawner.spawn(ble_gatt_task(registry, ble_connector)).ok();
```

### Status Notifications

The BLE task monitors component state changes and pushes notifications:
- Lock state changes → Notify Status characteristic
- Component availability changes → Notify Status characteristic
- Command responses → Notify Response characteristic

## Risks / Trade-offs

### Risk 1: BLE Stack Complexity
- **Risk:** `bleps` may have bugs or missing features
- **Mitigation:** Start with minimal GATT server, expand incrementally

### Risk 2: JSON Message Size
- **Risk:** Status messages may exceed BLE MTU
- **Mitigation:** Keep ComponentStatus compact; use abbreviated field names if needed

### Risk 3: Radio Coexistence
- **Risk:** BLE may conflict with WiFi/Thread operations
- **Mitigation:** ESP32-C6 has COEX hardware; `esp-radio` handles coordination

## Memory Budget

| Component | Estimated RAM |
|-----------|---------------|
| BLE connection context | ~2KB |
| GATT attribute table | ~1KB |
| JSON serialization buffer | 512B |
| Command/Response channels | 256B |
| **Total BLE overhead** | ~4KB |

Available heap after radio init: ~64KB (plenty of headroom)

## Testing Strategy

1. **Unit tests:** JSON serialization in `smart-lock-core`
2. **Integration:** Use `nRF Connect` app to test GATT characteristics
3. **Wokwi:** Simulate BLE advertising (limited GATT support)
4. **Hardware:** Full end-to-end with companion app

## Open Questions

1. ~~Should logs include timestamps?~~ **Decided:** No, keep logs simple; timestamps add complexity without much value for debugging.
2. ~~Authentication/pairing model?~~ **Deferred:** Phase 2 focuses on basic connectivity; security enhancements in later phases.
