# Project Context

> This document captures the target architecture and original phased roadmap. It is not a live implementation checklist. See `README.md` for the current implemented/planned boundary. The firmware now contains a development-only, unauthenticated BLE GATT service, but it has not been validated on BLE hardware. The only recorded hardware validation to date is the GPIO0 button-to-GPIO22 servo lock/unlock path; LED, NFC, UWB, and BLE behavior have not been inferred as hardware-validated.

## Purpose
Matter-compatible smart lock system with modular, multi-protocol unlock capabilities. All components are optional and independently testable:

### Core Platform
- **ESP32-C6**: Thread/BLE/WiFi 6 capable MCU (only required component)

### Optional Features (add incrementally)
- **Matter over Thread**: Primary smart home connectivity
- **Apple Home Key**: NFC tap-to-unlock (requires PN532 module)
- **UWB/Aliro**: Proximity-based unlock (requires DWM3000 module)
- **Servo control**: High-speed mechanical actuation (requires DS3225 servo, ~0.25 sec lock/unlock)
- **Secure storage**: Hardware key protection (requires ATECC608B secure element)
- **Sensors**: Door state detection (requires reed switch) and manual button (always available on IO0)
- **Status feedback**: Visual indication (requires WS2812B LED)

### Design Philosophy
Build and test features incrementally. Each component can be added one at a time, enabling iterative development without requiring all hardware upfront.

### System Architecture
```
┌─────────────────────────────────────────────────────────┐
│              Companion App (Tauri)                      │
│         Desktop: macOS/Windows/Linux                    │
│         Mobile: iOS/Android (future)                    │
│                                                         │
│  Frontend (Svelte/React/Vue)  │  Backend (Rust)        │
│  - Configuration UI           │  - btleplug (BLE)      │
│  - Calibration controls       │  - reqwest (HTTP)      │
│  - Diagnostics dashboard      │  - shared-types        │
└────────────┬────────────────────────────────────────────┘
             │
             │ BLE GATT / WiFi HTTP / USB Serial
             │
             ▼
┌─────────────────────────────────────────────────────────┐
│           ESP32-C6 Smart Lock Firmware                  │
│                                                         │
│  Core (always):                Optional Modules:        │
│  - Embassy async runtime        - Servo (PWM)          │
│  - BLE GATT server             - UWB (DWM3000/SPI)     │
│  - Component registry          - NFC (PN532/UART)      │
│  - Command handler             - SecureElement (I2C)   │
│  - Matter/Thread stack         - Reed switch (GPIO)    │
│  - WiFi HTTP API (optional)    - Status LED (GPIO)     │
│                                                         │
│  Communication:                 Hardware:               │
│  - BLE: Discovery & config      - Thread radio         │
│  - WiFi: Fast config & OTA      - WiFi 6 radio         │
│  - Matter: Smart home control   - Crypto acceleration  │
│  - USB Serial: Debug logs       - 8MB Flash            │
└─────────────────────────────────────────────────────────┘
             │
             │ Matter/Thread
             │
             ▼
┌─────────────────────────────────────────────────────────┐
│           Smart Home Ecosystems                         │
│  - Apple Home (HomeKit/Matter)                          │
│  - Google Home (Matter)                                 │
│  - Home Assistant (Matter)                              │
└─────────────────────────────────────────────────────────┘
```

### Repository Structure
```
smart-lock/
├── Cargo.toml                # Workspace root
├── openspec/                 # Design documents
│   ├── project.md           # This file
│   ├── companion-app.md     # Companion app design
│   └── AGENTS.md            # OpenSpec workflow
│
├── firmware/                 # ESP32-C6 embedded firmware
│   ├── Cargo.toml
│   ├── src/
│   │   ├── bin/main.rs      # Application entry point
│   │   └── lib.rs           # Library code
│   ├── build.rs             # Build script
│   └── wokwi.toml           # Simulator config
│
├── companion-app/            # Tauri companion application
│   ├── src-tauri/           # Rust backend
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── main.rs      # Tauri app entry
│   │   │   ├── ble/         # BLE communication
│   │   │   ├── wifi/        # WiFi HTTP client
│   │   │   └── commands.rs  # Tauri commands
│   │   └── tauri.conf.json
│   │
│   ├── src/                 # Frontend (Svelte/React/Vue)
│   │   ├── App.svelte
│   │   ├── lib/
│   │   │   ├── components/
│   │   │   └── stores/
│   │   └── main.ts
│   │
│   ├── package.json
│   └── vite.config.ts
│
└── shared-types/             # Shared type definitions
    ├── Cargo.toml
    └── src/
        ├── lib.rs           # Core types (no_std compatible)
        ├── commands.rs      # Command protocol types
        └── status.rs        # Status/response types
```

## Tech Stack

### Software
- **Language**: Rust (no_std embedded, 2024 edition)
- **Target**: riscv32imac-unknown-none-elf
- **Async Runtime**: Embassy (embassy-executor, embassy-time, embassy-sync)
- **Hardware Abstraction**: esp-hal (~1.3)
- **RTOS**: esp-rtos (0.5.0)
- **Wireless**: esp-radio (WiFi + BLE + Thread coexistence)
- **BLE Stack**: trouble-host (async Rust host, shared by phones and Matter pairing)
- **Network Stack**: smoltcp (TCP/IP for embedded)
- **Logging**: defmt + rtt-target
- **Simulator**: Wokwi (for testing without hardware)
- **Bootloader**: esp-bootloader-esp-idf

### Hardware Platform
- **MCU**: ESP32-C6-DevKitC-1-N8 (RISC-V, 8MB Flash)
  - Thread/BLE/WiFi 6 radio
  - Hardware cryptography acceleration
  - USB-C powered (5V 3A)

### Peripheral Modules
- **UWB Radio**: DWM3000 (Qorvo)
  - FiRa/Apple U1 compatible
  - SPI interface (IO4-IO9)
  - Proximity detection for auto-unlock

- **NFC Reader**: PN532 V3
  - Apple Home Key support
  - UART interface (IO10-IO11)
  - 13.56 MHz ISO/IEC 14443 Type A/B

- **Secure Element**: ATECC608B (Microchip)
  - Hardware key storage
  - I2C interface (IO18-IO19, address 0x60)
  - ECDH/ECDSA operations

- **Actuator**: DS3225 Servo Motor
  - 25 kg-cm torque, 180° rotation
  - PWM control (IO22, 50Hz)
  - 5V direct power, 2.5A peak
  - 0.25 sec lock/unlock time

- **Sensors**:
  - Reed switch (IO23): Door closed detection
  - Tactile button (IO0): Manual unlock/pairing

- **Status Indicator**: WS2812B addressable RGB LED (IO2)

### Companion Application
- **Framework**: Tauri (Rust backend + web frontend)
- **Frontend**: Svelte/React/Vue with TypeScript
- **Backend Crates**:
  - `btleplug`: Cross-platform BLE communication
  - `reqwest`: WiFi HTTP client
  - `serialport`: USB serial debugging
- **Type Sharing**: Shared Rust workspace for firmware/app type definitions
- **Platforms**: Desktop (macOS/Windows/Linux) + Mobile (iOS/Android via Tauri Mobile)
- **Purpose**: Configuration, calibration, diagnostics, and firmware updates
- **See**: `openspec/companion-app.md` for detailed design

### Protocols & Standards
- **Matter**: Smart home connectivity layer
- **Thread**: Low-power mesh networking (802.15.4)
- **Apple Home Key**: NFC credential standard
- **UWB/Aliro**: Ranging-based access control (FiRa consortium)
- **BLE**: Commissioning, backup connectivity, and app communication
- **HTTP REST**: WiFi-based configuration API for companion app

## Project Conventions

### Code Style
- **No standard library**: All code must be `#![no_std]` compatible
- **Clippy enforcement**:
  - Stack size threshold: 1024 bytes maximum
  - `clippy::large_stack_frames` is denied
  - `clippy::mem_forget` is denied (unsafe with esp_hal types holding DMA buffers)
  - Main function allows larger stack frames (marked with `#[allow]`)
- **Minimum Rust version**: 1.100 for firmware (pinned to 1.101.0 in `firmware/rust-toolchain.toml`)
- **Toolchain**: Stable with rust-src component
- **Error handling**: Use defmt for logging panics and errors
- **Modular design**: Features enabled only when hardware is detected/working
- **API-first communication**: All firmware features exposed via BLE GATT and WiFi HTTP APIs for companion app integration
- **Type-safe protocols**: Commands and responses use shared Rust types between firmware and companion app

### Architecture Patterns
- **Async-first architecture**: Uses Embassy for async/await in embedded context
- **Embassy executor**: Single-threaded RISC-V executor (arch-riscv32)
- **Cargo workspace**: Monorepo with firmware, companion app, and shared types
  - `firmware/`: no_std embedded Rust for ESP32-C6
  - `companion-app/src-tauri/`: std Rust backend for Tauri
  - `shared-types/`: no_std-compatible types used by both
  - Type safety across firmware/app boundary via shared Rust code
- **Modular component design**:
  - Each peripheral module (UWB, NFC, secure element, servo, sensors) is independent
  - Hardware detection at runtime - features only enabled if component responds
  - Graceful degradation if optional components are missing or fail
  - No hard dependencies between modules (e.g., lock works without ATECC608B)
  - Each component can be controlled individually via separate async tasks
- **Hardware initialization order**:
  1. RTT (Real-Time Transfer) for logging
  2. HAL configuration with max CPU clock
  3. Heap allocators (65KB reclaimed + 64KB for COEX)
  4. Timer groups and software interrupts for esp-rtos
  5. esp-rtos time driver initialization
  6. Radio initialization (WiFi + BLE + Thread)
  7. Probe for optional peripherals (with timeouts/error handling)
- **Component lifecycle**:
  - Initialize → Probe/Detect → Enable features if available
  - Each component reports its status independently
  - System works with ESP32-C6 alone (all peripherals optional)
  - Graceful feature degradation when hardware missing:
    - Matter/Thread: Testable without servo (commands logged)
    - NFC: Testable without servo (authentication verified, unlock logged)
    - UWB: Testable without servo (ranging works, unlock logged)
    - Servo: Can test manually without wireless features
- **Memory management**: Custom heap allocators using esp-alloc
- **Panic handling**: Custom panic handler with defmt logging (infinite loop)

### Testing Strategy

**Firmware:**
- **Simulation**: Wokwi simulator configuration for testing without hardware
- **Debug builds**: Always optimized (`opt-level = "s"`) because unoptimized is too slow
- **Linker script validation**: Custom build.rs provides helpful error messages for common linker issues
- **RTT debugging**: Real-Time Transfer for log output during development
- **Component mocking**: Each module testable independently without physical hardware

**Companion App:**
- **BLE testing**: Test against real ESP32-C6 or BLE simulator
- **UI development**: Mock backend responses for rapid frontend iteration
- **Type safety**: Shared Rust types prevent protocol mismatches
- **Cross-platform**: Test on macOS/Windows/Linux desktop before mobile deployment

**Integration:**
- **End-to-end**: Test firmware ↔ app communication via BLE and WiFi
- **Protocol validation**: Verify command/response serialization
- **Component detection**: Test graceful handling of missing hardware
- **Concurrent development**: Firmware and app teams can work independently using shared type definitions

### Git Workflow
- **Main branch**: `main`
- Currently in initial development phase (first commit only)

## Domain Context

### Embedded Systems
- **Resource constraints**: No heap by default, limited RAM
- **Real-time requirements**: Hardware interrupts, timing-sensitive servo control
- **Radio coexistence**: Thread/WiFi/BLE share radio, coordinated by COEX layer
- **DMA safety**: Direct Memory Access buffers must not be dropped during transfers
- **ESP32-C6 specifics**:
  - RISC-V 32-bit architecture with hardware FPU
  - Thread/WiFi 6/BLE 5.0 support
  - Hardware crypto acceleration (AES, SHA, RSA, ECC)
  - Software and hardware interrupt controllers
  - Multiple timer groups

### Smart Lock Domain
- **Core functionality**: ESP32-C6 only (all peripherals are optional and modular)
- **Development philosophy**: Test and develop each feature independently
- **Physical security**: Lock should fail-secure when servo is present (maintain locked state on power loss if possible)
- **Servo mechanics** (optional module):
  - PWM control at 50Hz (20ms period)
  - Pulse width: 500µs (0°) to 2500µs (180°)
  - Requires calibration for specific lock geometry (LOCKED_ANGLE, UNLOCKED_ANGLE)
  - Power-down after movement to reduce heat/noise/current draw
  - DS3225: 25 kg-cm torque, ~0.25 sec for 100° rotation
- **Unlock methods** (all optional except manual button):
  - Matter over Thread: Primary smart home integration
  - Apple Home Key (NFC): Requires PN532 module
  - UWB/Aliro: Proximity unlock, requires DWM3000 module
  - Manual button: Always available (IO0)
- **Security features** (modular):
  - ATECC608B secure element: Hardware key storage if available
  - Fallback to software crypto if secure element missing (log security warning)
  - Reed switch (IO23): Door state sensing (optional enhancement)
- **Status feedback**: WS2812B LED for visual state indication (optional)

### Pin Assignments (ESP32-C6-DevKitC-1)
| GPIO | Function | Direction | Module | Required? |
|------|----------|-----------|--------|-----------|
| IO0 | Manual button | Input | DevKit button | Yes (built-in) |
| IO2 | Status LED | Output | WS2812B | No |
| IO4 | SPI_CLK | Output | DWM3000 | No |
| IO5 | SPI_MISO | Input | DWM3000 | No |
| IO6 | SPI_MOSI | Output | DWM3000 | No |
| IO7 | UWB_CS | Output | DWM3000 | No |
| IO8 | UWB_RST | Output | DWM3000 | No |
| IO9 | UWB_IRQ | Input | DWM3000 | No |
| IO10 | NFC_TX | Output | PN532 | No |
| IO11 | NFC_RX | Input | PN532 | No |
| IO18 | I2C_SDA | Bidir | ATECC608B | No |
| IO19 | I2C_SCL | Output | ATECC608B | No |
| IO22 | SERVO_PWM | Output | DS3225 | No |
| IO23 | REED_SWITCH | Input | Reed sensor | No |

**Note**: I2C requires 4.7kΩ external pull-ups on SDA/SCL

### Power Budget
- **Idle**: ~200mA @ 5V (ESP32 + peripherals)
- **Peak**: ~3A @ 5V (servo movement: 2.5A + system: 0.5A)
- **Power supply**: USB-C 5V 3A minimum
- **Capacitor**: 1000µF 10V recommended across servo power for peak current smoothing
- **Component power**:
  - ESP32-C6: 80mA typical, 350mA peak
  - DWM3000: 30mA typical, 160mA peak
  - PN532: 50mA typical, 150mA peak
  - ATECC608B: 1mA typical, 5mA peak
  - WS2812B: 20mA typical, 60mA peak
  - Servo idle: 10mA
  - Servo moving: 2.5A peak

### Component Detection Strategy
Each peripheral module should:
1. Attempt initialization with timeout (prevent hang if hardware missing)
2. Log success/failure via defmt
3. Register available features in a capability registry
4. Allow individual enable/disable control at runtime
5. Provide status query interface
6. Return graceful errors if used when unavailable
7. Expose status to companion app via BLE/WiFi APIs

**Examples**:
- ATECC608B not detected → Log warning, use software crypto
- PN532 not detected → Disable Home Key feature, continue operation
- DWM3000 not detected → Disable UWB/Aliro feature, continue operation
- Servo not detected → Log lock/unlock commands instead of actuating, allow testing wireless features
- Reed switch not detected → Operate without door state sensing
- WS2812B not detected → Log status changes to console instead of showing colors

### Companion App Communication
The firmware exposes configuration and diagnostic interfaces via multiple protocols:

**BLE GATT Service** (primary configuration interface):
- Custom service UUID: `12345678-1234-1234-1234-123456789abc`
- Characteristics:
  - Component Status (Read, Notify): Current hardware detection state
  - Command (Write): JSON commands for configuration/control
  - Response (Read, Notify): JSON responses to commands
  - Logs (Notify): Real-time defmt log streaming

**WiFi HTTP API** (optional, when WiFi configured):
- Soft-AP mode for initial setup or STA mode when connected
- REST endpoints:
  - `GET /api/status`: System and component status
  - `POST /api/servo/angle`: Set servo angle (calibration)
  - `POST /api/servo/calibrate`: Save lock positions
  - `POST /api/wifi/config`: Configure WiFi credentials
  - `POST /api/ota/upload`: Firmware update upload
  - `POST /api/factory-reset`: Factory reset

**USB Serial** (development only):
- Direct RTT log output
- Emergency recovery interface

**Command Protocol** (JSON over BLE or HTTP):
```json
// App → Lock
{"cmd": "GetStatus"}
{"cmd": "ServoSetAngle", "angle": 90}
{"cmd": "ServoSavePositions", "locked": 45, "unlocked": 145}
{"cmd": "WifiConfig", "ssid": "...", "password": "..."}

// Lock → App
{
  "result": "ok",
  "components": {
    "servo": {"available": true, "angle": 90},
    "uwb": {"available": false},
    // ... other components
  }
}
```

**Type Safety**: Command and response types defined in `shared-types/` workspace member, shared between firmware (no_std) and companion app (std).

## Important Constraints
- **No dynamic allocation by default**: Must explicitly configure heap allocators
- **Stack size limits**: Strict 1024-byte threshold for most functions due to limited RAM
- **Binary size optimization**: All profiles optimize for size (`opt-level = "s"`)
- **No standard library**: Cannot use std library functions, only core and alloc
- **Hardware limitations**:
  - Limited RAM (requires careful heap management)
  - Shared WiFi/BLE/Thread radio (coexistence mode)
  - RISC-V instruction set constraints
- **Bootloader requirements**: Must include esp-idf app descriptor
- **Modular component constraints**:
  - No hard dependencies on any peripherals (all are optional: servo, ATECC608B, DWM3000, PN532, sensors, LED)
  - System boots and operates with ESP32-C6 alone (for development/testing)
  - Each peripheral must handle initialization failures gracefully
  - Features enabled dynamically based on detected hardware
  - Component failures must not crash the system
  - Use fallback strategies when components unavailable:
    - No servo: Wireless/NFC features testable, log lock commands instead of actuating
    - No ATECC608B: Use software crypto with security warning
    - No sensors: Operate without door state feedback
    - No LED: Log status changes instead of visual feedback

## External Dependencies

### Firmware
- **ESP-IDF**: Bootloader format and app descriptor requirements
- **Wokwi**: External simulator for hardware emulation
- **RTT protocol**: For real-time logging during development
- **Espressif HAL ecosystem**: esp-hal, esp-radio, esp-alloc, esp-rtos
- **Embassy ecosystem**: async runtime for embedded Rust

### Companion App
- **Tauri**: Cross-platform app framework (Rust + web)
- **btleplug**: Cross-platform BLE communication library
- **reqwest**: HTTP client for WiFi communication
- **serde/serde_json**: Serialization (shared with firmware)
- **Frontend framework**: Svelte, React, or Vue (developer choice)
- **Tailwind CSS**: Styling framework
- **Platform APIs**:
  - iOS: HomeKit for Matter commissioning, CoreNFC for Home Key
  - Android: Google Home Matter SDK
  - Desktop: Native BLE and USB serial access

### Shared Infrastructure
- **Cargo workspace**: Monorepo structure for firmware, app, and shared types
- **shared-types crate**: Type definitions used by both firmware (no_std) and app (std)
- **Type generation**: Optional `specta` + `tauri-specta` for TypeScript type generation

## Development Phases

The modular architecture allows incremental hardware addition and testing. Firmware and companion app can be developed in parallel. The checklists below are historical planning artifacts, not authoritative progress tracking; completed code may span phases while end-to-end validation remains outstanding.

### Phase 1: Core Platform (ESP32-C6 only)
**Firmware:**
- [ ] Basic firmware boots
- [ ] Embassy async runtime working
- [ ] RTT logging operational
- [ ] Manual button detection (IO0)
- [ ] Component detection framework implemented
- [ ] BLE GATT service skeleton

**Companion App:**
- [ ] Tauri project setup
- [ ] Shared-types workspace member created
- [ ] BLE scanning implementation (btleplug)
- [ ] Device discovery UI
- [ ] USB serial log viewer

### Phase 2: Wireless Connectivity & Configuration
**Firmware:**
- [ ] WiFi connectivity
- [ ] BLE advertising with device name
- [ ] BLE GATT characteristics (command, response, status)
- [ ] Command handler for GetStatus
- [ ] HTTP server for WiFi configuration (optional)
- [ ] Thread network formation
- [ ] Matter commissioning support

**Companion App:**
- [ ] BLE connection to lock
- [ ] Send/receive commands via BLE
- [ ] Component status dashboard UI
- [ ] WiFi configuration form
- [ ] Matter QR code display
- [ ] Platform-specific commissioning (iOS/Android)

### Phase 3: Status Feedback (add WS2812B LED)
**Firmware:**
- [ ] LED initialization and detection
- [ ] Color-based status indication
- [ ] Integration with wireless events
- [ ] Report LED status via API

**Companion App:**
- [ ] LED test button in diagnostics
- [ ] Visual feedback for LED state

### Phase 4: Physical Lock (add DS3225 servo)
**Firmware:**
- [ ] Servo PWM generation
- [ ] ServoSetAngle command handler
- [ ] ServoSavePositions command handler
- [ ] Calibration persistence (flash storage)
- [ ] Lock/unlock via Matter commands
- [ ] Power management (disable after movement)

**Companion App:**
- [ ] Interactive servo calibration UI
- [ ] Real-time angle slider
- [ ] Save lock/unlock positions
- [ ] Test lock cycle button
- [ ] Visual position indicators

### Phase 5: Door Sensing (add reed switch)
**Firmware:**
- [ ] Reed switch detection
- [ ] Door state reporting to Matter
- [ ] Prevent locking when door open
- [ ] Door state in status API

**Companion App:**
- [ ] Door state indicator in dashboard
- [ ] Alert when trying to lock with door open

### Phase 6: NFC Home Key (add PN532)
**Firmware:**
- [ ] PN532 UART communication
- [ ] Apple Home Key protocol
- [ ] Tap-to-unlock flow
- [ ] Express Mode support
- [ ] Credential storage

**Companion App:**
- [ ] NFC module status display
- [ ] Home Key provisioning UI (iOS)
- [ ] NFC test interface
- [ ] Credential management

### Phase 7: Secure Storage (add ATECC608B)
**Firmware:**
- [ ] I2C communication with secure element
- [ ] Key generation and storage
- [ ] Integration with NFC authentication
- [ ] Migrate from software crypto
- [ ] Report secure element status

**Companion App:**
- [ ] Secure element status indicator
- [ ] Key generation UI
- [ ] Security warnings when using software crypto

### Phase 8: UWB Proximity (add DWM3000)
**Firmware:**
- [ ] DWM3000 SPI communication
- [ ] FiRa ranging protocol
- [ ] Proximity detection
- [ ] Auto-unlock based on distance
- [ ] UWB status API

**Companion App:**
- [ ] UWB module status display
- [ ] Ranging distance visualization
- [ ] Proximity threshold configuration
- [ ] UWB test interface

### Phase 9: Advanced Features
**Firmware:**
- [ ] OTA firmware update support
- [ ] Factory reset protection
- [ ] Persistent configuration storage
- [ ] Low-power modes

**Companion App:**
- [ ] OTA firmware upload UI
- [ ] Progress indicator for updates
- [ ] Factory reset with confirmation
- [ ] Export/import configuration
- [ ] Advanced diagnostics and metrics

Each phase is independently testable and does not require hardware from other phases. The companion app adapts its UI based on detected components.

---

## Related Documentation

- **Companion App Design**: See `openspec/companion-app.md` for detailed Tauri application architecture, UI mockups, BLE/WiFi protocols, and implementation guide
- **OpenSpec Workflow**: See `openspec/AGENTS.md` for the change proposal and specification workflow
- **Hardware Design**: See design document for Bill of Materials, wiring diagrams, and mechanical assembly details
