# Smart Lock

Experimental ESP32-C6 smart-lock firmware with a hardware-agnostic Rust core and a Tauri/Svelte companion-app scaffold.

## Project Structure

```
smart-lock/
├── firmware/              # ESP32-C6 embedded firmware (Rust, no_std)
├── companion-app/         # Tauri configuration app (Rust + Svelte)
├── openspec/             # Design documents and specifications
└── Cargo.toml            # Workspace root
```

## Current Status

Implemented today:

- ESP32-C6 Embassy firmware initialization and component registry
- One lock controller with a permission check, used by the button, Bluetooth and Matter. The servo moves only after an allowed request, never at power-on
- Lock position from two thumb-turn switches on GPIO20 (locked) and GPIO21 (unlocked); the switches aren't fitted yet
- Apple Home (Matter over Wi-Fi) as a separate build, not yet tested on hardware
- WS2812B status LED, PN532 NFC, and DW3000 UWB probing/task foundations
- Development-only BLE advertising and an unauthenticated GATT service for status, commands, responses, and selected text diagnostics
- Host-testable `no_std` lock-state, component-status, and protocol logic
- Tauri 2 + Svelte 5 starter app with frontend checks and tests

Planned or incomplete:

- BLE authentication and companion-app device communication
- Apple Home Key authentication, and Aliro/UWB unlock flows
- Secure-element and reed-switch integration
- Smart-lock configuration, calibration, and diagnostics UI

The BLE service is not production-safe: nearby clients can issue actuator commands without authentication. Discovery, subscriptions, disconnect behavior, and lock/unlock commands have been validated on an ESP32-C6 board from a Mac client; other clients and larger-scale interoperability have not.

## Quick Start

### Prerequisites

- Rust stable for the host crates; the firmware pins 1.101.0 in `firmware/rust-toolchain.toml`
- Bun (for companion app frontend)
- ESP32-C6 development board

### Building the Firmware

```bash
cd firmware
cargo build --release
```

This build contains the open Bluetooth service. For Apple Home instead, use the `matter` build, which leaves that service out:

```bash
cargo build --release --no-default-features --features matter
```

Until the thumb-turn switches are fitted, add `bench-assumed-position` to either build (`--features bench-assumed-position`, or `--features matter,bench-assumed-position`). It assumes every move succeeds, so use it only on the bench. Without it and without switches, each move is reported as a jam, and the button only ever asks to lock.

### Running the Companion App

```bash
cd companion-app
bun install --frozen-lockfile
bun run tauri dev
```

### Building Both

```bash
# Core tests (from the repository root)
cargo test --all-features --package smart-lock-core

# Firmware cross-build
(cd firmware && cargo build --release)

# Frontend checks
(cd companion-app && bun run check && bun run lint && bun run test)

# Full desktop bundle (requires Tauri platform dependencies)
(cd companion-app && bun run tauri build)
```

## Development Setup

Install pre-commit hooks to catch issues before they reach CI:

```bash
brew install lefthook   # macOS
lefthook install        # enable git hooks
```

Hooks run only for relevant changed files. Rust checks are split by host and embedded build context; frontend changes run type checking, linting, formatting, and unit tests.

## Documentation

- **Project Overview**: `openspec/project.md`
- **Firmware Testing**: `firmware/TESTING.md`
- **Development Workflow**: `openspec/AGENTS.md`

## Development Philosophy

Build and test features incrementally. Each hardware component can be added one at a time, enabling iterative development without requiring all hardware upfront.

The intended companion app will adapt to detected components; the current UI is still the Tauri starter screen.

## License

MIT
