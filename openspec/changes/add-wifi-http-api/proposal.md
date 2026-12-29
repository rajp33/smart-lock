# Change: Add WiFi HTTP API for Device Communication

**Change ID:** `add-wifi-http-api`
**Status:** Proposed
**Created:** 2026-01-23
**Depends on:** `add-ble-gatt-service` (must complete first)

## Why

With BLE GATT providing the primary configuration interface, WiFi HTTP API offers a complementary communication path that enables:

1. **Faster data transfer**: HTTP over WiFi is significantly faster than BLE for bulk operations (firmware OTA, diagnostic logs)
2. **Soft-AP provisioning**: Allow initial WiFi credential setup without requiring a separate BLE connection
3. **Local network integration**: Enable Home Assistant and other local smart home controllers to communicate directly
4. **Development convenience**: REST endpoints are easier to test with tools like curl, Postman

Per `project.md` Phase 2, WiFi HTTP API is an optional enhancement after BLE GATT, providing an alternative channel for the same commands.

## What Changes

### Firmware
- Add WiFi Soft-AP mode for initial provisioning (SSID: "SmartLock-XXXX-Setup")
- Add WiFi STA mode for connecting to user's network
- Implement HTTP server using `smoltcp` or `picoserve` (lightweight async HTTP)
- REST API endpoints matching BLE commands:
  - `GET /api/status` - Current component and lock status
  - `POST /api/lock` - Lock the door
  - `POST /api/unlock` - Unlock the door
  - `POST /api/servo/angle` - Set servo angle (calibration)
  - `POST /api/servo/calibrate` - Save lock/unlock positions
  - `POST /api/wifi/config` - Configure WiFi credentials
  - `POST /api/led/color` - Set LED color
  - `GET /api/health` - Simple health check
- Store WiFi credentials in flash (non-volatile storage)
- Automatic mode switching: Soft-AP → STA after credential configuration

### Shared Types (smart-lock-core)
- Add `WifiConfig` type for SSID/password storage
- Add `WifiStatus` enum (Disconnected, Connecting, Connected, SoftAP)
- Extend `ComponentStatus` to include WiFi state
- Reuse existing `Command`/`Response` types for HTTP request/response bodies

### Firmware State Machine
```
                    ┌─────────────────────┐
                    │     Boot            │
                    └─────────┬───────────┘
                              │
                    ┌─────────▼───────────┐
                    │  Check saved WiFi   │
                    │     credentials     │
                    └─────────┬───────────┘
                              │
              ┌───────────────┴───────────────┐
              │                               │
    ┌─────────▼─────────┐         ┌──────────▼─────────┐
    │  No credentials   │         │  Has credentials   │
    │  → Start Soft-AP  │         │  → Connect to STA  │
    └─────────┬─────────┘         └──────────┬─────────┘
              │                               │
    ┌─────────▼─────────┐         ┌──────────▼─────────┐
    │  HTTP server on   │         │  HTTP server on    │
    │  192.168.4.1      │         │  DHCP-assigned IP  │
    └───────────────────┘         └────────────────────┘
              │                               │
              │  POST /api/wifi/config        │
              │  with SSID + password         │
              └───────────────────────────────┤
                                              │
                              ┌───────────────▼───────────┐
                              │  Reboot → Connect to STA  │
                              └───────────────────────────┘
```

## Impact

- **Affected specs:** Creates new `firmware-wifi-http` capability
- **Affected code:**
  - `firmware/src/wifi/` (new module)
  - `firmware/src/http/` (new module)
  - `firmware/src/storage/` (new module for NVS)
  - `firmware/src/bin/main.rs` (spawn WiFi/HTTP tasks)
  - `smart-lock-core/src/wifi.rs` (new types)
  - `firmware/Cargo.toml` (add dependencies)
- **Dependencies:**
  - `picoserve` or embedded HTTP server (TBD based on esp32-c6 support)
  - `embedded-storage` for flash persistence
- **Breaking changes:** None (additive feature)
- **Resource impact:**
  - ~20KB additional flash for HTTP server code
  - ~8KB RAM for WiFi buffers (already allocated for BLE coex)

## Success Criteria

1. Device starts in Soft-AP mode when no WiFi credentials are saved
2. User can connect to Soft-AP and access HTTP endpoints at 192.168.4.1
3. POST to `/api/wifi/config` saves credentials and triggers reconnect
4. Device connects to user's WiFi network with saved credentials
5. All REST endpoints return valid JSON matching BLE response format
6. Lock/unlock commands work identically to BLE interface
7. Device handles WiFi disconnection gracefully (retry + fallback to Soft-AP)
8. No regression in BLE functionality (coexistence works)

## Open Questions

1. **HTTP library choice**: Should we use `picoserve` (Embassy-native), `smoltcp` raw, or another solution?
   - **Recommendation:** Research `picoserve` first—it's designed for Embassy and async HTTP
2. **Authentication**: Should HTTP endpoints require authentication?
   - **Decided by `add-ble-authentication`:** Yes. Lock and unlock need the same proven phone session and the same permission check as Bluetooth, from the first version. No endpoint may move the lock without them
3. **mDNS discovery**: Should the device advertise via mDNS (e.g., `smartlock-xxxx.local`)?
   - **Recommendation:** Nice-to-have, defer to future enhancement
4. **Concurrent connections**: How many simultaneous HTTP connections to support?
   - **Recommendation:** 2-4 connections (resource-constrained)

## Alternatives Considered

**Alternative 1: WebSocket instead of REST**
- Pros: Persistent connection, real-time updates
- Cons: More complex, higher memory usage, REST is simpler for configuration
- **Rejected:** REST is sufficient for configuration commands; BLE provides real-time notifications

**Alternative 2: Skip WiFi, BLE only**
- Pros: Simpler, one communication path
- Cons: OTA updates slower, no local network integration, harder debugging
- **Rejected:** WiFi provides valuable complementary capabilities per project spec

**Alternative 3: Implement Matter over WiFi**
- Pros: Direct smart home integration
- Cons: Matter over Thread is the primary path per project.md; WiFi Matter adds complexity
- **Rejected:** Focus on Thread for Matter; WiFi HTTP for configuration/debugging

## References

- openspec/project.md: WiFi HTTP API specification (lines 354-366)
- openspec/project.md: Phase 2 checklist (lines 456-473)
- openspec/changes/add-ble-gatt-service/proposal.md: BLE interface design
- firmware/src/bin/main.rs:84-87: Existing WiFi controller initialization
