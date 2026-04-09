# Design: WiFi HTTP API

**Change ID:** `add-wifi-http-api`

## Context

The smart lock firmware needs a secondary communication interface alongside BLE GATT. WiFi HTTP provides faster data transfer, easier debugging with standard tools, and enables OTA updates in future phases.

### Constraints
- ESP32-C6 has shared radio for WiFi/BLE/Thread (coexistence managed by esp-radio)
- Limited RAM (~200KB usable) must accommodate both BLE and WiFi stacks
- Embassy async runtime requires non-blocking HTTP server
- Must work with or without external WiFi network (Soft-AP fallback)

### Stakeholders
- End users: Configure lock via browser or companion app over WiFi
- Developers: Debug and test via curl/Postman
- Home Assistant: Direct local API integration

## Goals / Non-Goals

**Goals:**
- Provide REST API matching BLE GATT command set
- Enable WiFi provisioning via Soft-AP mode
- Persist WiFi credentials across reboots
- Coexist with BLE without degradation

**Non-Goals:**
- WebSocket real-time updates (BLE handles notifications)
- HTTPS/TLS (deferred to future phase)
- mDNS service discovery (nice-to-have, deferred)
- Matter over WiFi (Thread is primary Matter transport)

## Decisions

### Decision 1: HTTP Server Library

**Decision:** Use `picoserve` for async HTTP server

**Rationale:**
- Designed for Embassy async runtime
- Minimal memory footprint (~10KB)
- Active maintenance, ESP32 support
- Built-in routing and JSON support

**Alternatives considered:**
- `smoltcp` raw: Too low-level, requires manual HTTP parsing
- `edge-http`: Less mature than picoserve
- Custom implementation: Unnecessary complexity

### Decision 2: WiFi Mode Strategy

**Decision:** Start in Soft-AP mode, switch to STA after configuration

**State machine:**
```
Boot → Check NVS for credentials
  ├── No credentials → Start Soft-AP (192.168.4.1)
  └── Has credentials → Attempt STA connection
                         ├── Success → Run in STA mode
                         └── Fail (5 retries) → Fall back to Soft-AP
```

**Rationale:**
- Users can always configure device via Soft-AP
- Graceful degradation if WiFi network unavailable
- No hardcoded credentials needed

### Decision 3: Credential Storage

**Decision:** Use ESP-IDF NVS (Non-Volatile Storage) partition

**Rationale:**
- ESP32-C6 has dedicated NVS partition in flash
- `esp-storage` crate provides safe Rust interface
- Atomic writes prevent corruption
- 4KB default size sufficient for WiFi credentials

**Data format:**
```rust
struct StoredWifiConfig {
    ssid: heapless::String<32>,
    password: heapless::String<64>,
    checksum: u32,  // CRC32 for integrity
}
```

### Decision 4: API Authentication

**Decision:** No authentication in Phase 1 (local network only)

**Rationale:**
- Device only accessible on local network
- Matches BLE GATT (no pairing required initially)
- Reduces complexity for initial implementation
- Authentication can be added in future phase

**Future consideration:** Add simple token-based auth for sensitive endpoints (`/api/wifi/config`, `/api/unlock`)

### Decision 5: Concurrent Connection Limit

**Decision:** Maximum 2 simultaneous HTTP connections

**Rationale:**
- Each connection requires ~4KB buffer
- 2 connections = 8KB RAM dedicated to HTTP
- Sufficient for companion app + browser debugging
- More connections would impact BLE performance

## Architecture

### Module Structure

```
firmware/src/
├── wifi/
│   ├── mod.rs          # WiFi task, state machine
│   ├── config.rs       # WifiConfig loading/saving
│   ├── softap.rs       # Soft-AP mode implementation
│   └── station.rs      # Station mode implementation
├── http/
│   ├── mod.rs          # HTTP task
│   ├── server.rs       # picoserve server setup
│   ├── routes.rs       # Route definitions
│   └── handlers.rs     # Request handlers
└── storage/
    ├── mod.rs          # Storage abstraction
    └── nvs.rs          # ESP32 NVS implementation
```

### Data Flow

```
┌─────────────────┐     ┌─────────────────┐
│  HTTP Request   │     │   BLE Command   │
└────────┬────────┘     └────────┬────────┘
         │                       │
         ▼                       ▼
┌─────────────────────────────────────────┐
│           Command Router                │
│   (Parses JSON, creates Command enum)   │
└────────────────┬────────────────────────┘
                 │
                 ▼
┌─────────────────────────────────────────┐
│         Component Registry              │
│   (Dispatches to appropriate module)    │
└────────────────┬────────────────────────┘
                 │
    ┌────────────┼────────────┐
    ▼            ▼            ▼
┌───────┐   ┌───────┐   ┌───────┐
│ Servo │   │  LED  │   │ WiFi  │
└───────┘   └───────┘   └───────┘
```

### API Endpoints

| Method | Path | Request Body | Response |
|--------|------|--------------|----------|
| GET | `/api/health` | - | `{"status":"ok","version":"1.0"}` |
| GET | `/api/status` | - | `{"components":{...},"lock_state":"locked"}` |
| POST | `/api/lock` | - | `{"result":"ok"}` |
| POST | `/api/unlock` | - | `{"result":"ok"}` |
| POST | `/api/servo/angle` | `{"angle":90}` | `{"result":"ok"}` |
| POST | `/api/servo/calibrate` | `{"locked":45,"unlocked":145}` | `{"result":"ok"}` |
| POST | `/api/wifi/config` | `{"ssid":"...","password":"..."}` | `{"result":"ok"}` |
| POST | `/api/led/color` | `{"r":255,"g":0,"b":0}` | `{"result":"ok"}` |

### Error Responses

```json
{
  "result": "error",
  "code": "component_unavailable",
  "message": "Servo not detected"
}
```

Error codes match `ErrorCode` enum from smart-lock-core.

## Risks / Trade-offs

### Risk 1: Memory Pressure
- **Risk:** WiFi + HTTP + BLE exceeds available RAM
- **Mitigation:** Limit HTTP connections to 2, use streaming responses for large data

### Risk 2: Radio Coexistence Issues
- **Risk:** WiFi activity degrades BLE performance
- **Mitigation:** esp-radio handles coexistence; test thoroughly; can adjust WiFi TX power if needed

### Risk 3: Credential Security
- **Risk:** WiFi password stored in plain text on device
- **Mitigation:** NVS uses flash encryption (when enabled); local network only; physical access required anyway

### Risk 4: HTTP Library Compatibility
- **Risk:** picoserve may not work perfectly with esp-radio WiFi
- **Mitigation:** Early prototyping in Task 1.1; fallback to smoltcp if needed

## Migration Plan

This is a new capability (additive), no migration required.

### Rollout Steps:
1. Deploy with Soft-AP only (no STA)
2. Add STA mode after Soft-AP validated
3. Enable coexistence with BLE
4. Add remaining endpoints incrementally

### Rollback:
- Disable WiFi task spawn in main.rs
- Device continues working with BLE only

## Open Questions

1. **picoserve compatibility**: Does picoserve work with esp-radio WiFi stack?
   - **Action:** Investigate in Task 1.1 before committing

2. **Buffer sizes**: What are optimal buffer sizes for HTTP request/response?
   - **Action:** Profile during implementation, start with 1KB request / 512B response

3. **Timeout handling**: How long before idle HTTP connections are closed?
   - **Action:** Default to 30 seconds, make configurable if needed

## References

- [picoserve documentation](https://docs.rs/picoserve)
- [esp-storage crate](https://docs.rs/esp-storage)
- [Embassy networking guide](https://embassy.dev/embassy/dev/docs/networking.html)
- firmware/src/bin/main.rs:84-87: Existing WiFi initialization
