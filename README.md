# Smart Lock

Matter-compatible smart lock system with modular hardware support for ESP32-C6.

## Project Structure

```
smart-lock/
├── firmware/              # ESP32-C6 embedded firmware (Rust, no_std)
├── companion-app/         # Tauri configuration app (Rust + Svelte)
├── openspec/             # Design documents and specifications
└── Cargo.toml            # Workspace root
```

## Features (Modular)

All hardware components are optional and independently testable:

- **Core Platform**: ESP32-C6 (Thread/BLE/WiFi 6)
- **Matter over Thread**: Smart home connectivity
- **Servo Control**: Physical lock actuation (DS3225)
- **NFC Home Key**: Apple Home Key tap-to-unlock (PN532)
- **UWB/Aliro**: Proximity-based unlock (DWM3000)
- **Secure Element**: Hardware key storage (ATECC608B)
- **Sensors**: Door state (reed switch), manual button
- **Status LED**: Visual feedback (WS2812B)

## Quick Start

### Prerequisites

- Rust (stable channel, 1.88+)
- Bun (for companion app frontend)
- ESP32-C6 development board

### Building the Firmware

```bash
cd firmware
cargo build --release
```

### Running the Companion App

```bash
cd companion-app
bun install
bun run tauri dev
```

### Building Both

```bash
# Firmware
cd firmware && cargo build

# Companion app
cd companion-app && bun run tauri build
```

## Documentation

- **Project Overview**: `openspec/project.md`
- **Companion App Design**: `openspec/companion-app.md`
- **Development Workflow**: `openspec/AGENTS.md`

## Development Philosophy

Build and test features incrementally. Each hardware component can be added one at a time, enabling iterative development without requiring all hardware upfront.

The companion app automatically adapts its UI based on detected components.

## License

MIT
