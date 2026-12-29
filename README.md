# Smart Lock

Experimental ESP32-C6 smart-lock firmware with a hardware-agnostic Rust core and a companion website.

## Project Structure

```
smart-lock/
├── firmware/              # ESP32-C6 embedded firmware (Rust, no_std)
├── lock-client/           # Command-line test phone, with attacks (Rust)
├── companion-app/         # Companion website (Svelte, with the core in WebAssembly)
├── openspec/             # Design documents and specifications
└── Cargo.toml            # Workspace root
```

## Current Status

Implemented today:

- ESP32-C6 Embassy firmware initialization and component registry
- One lock controller with a permission check, used by the button, phones and Matter. The servo moves only after an allowed request, never at power-on
- Lock position from two thumb-turn switches on GPIO20 (locked) and GPIO21 (unlocked); the switches aren't fitted yet
- Apple Home (Matter over Wi-Fi) as a separate build, not yet tested on hardware
- WS2812B status LED, PN532 NFC, and DW3000 UWB probing/task foundations
- Bluetooth for enrolled phones only: quantum-safe sessions (ML-KEM and ML-DSA beside X25519 and P-256), pairing with the button and a setup code, invites, roles, one-use unlock tokens and an optional Touch ID check. Not yet tested on hardware
- Host-testable `no_std` lock-state, component-status, and protocol logic
- Companion website for pairing, locking, unlocking, activity and access. Tested against a simulated lock, not yet with the real one

Planned or incomplete:

- Protection of the lock's stored keys: until its own key is burned into the chip, anyone who can read the flash can read them
- Apple Home Key authentication, and Aliro/UWB unlock flows
- Secure-element and reed-switch integration
- Servo setup, sensor checks and the list of parts, in the firmware and on the website

Keep the lock off a real door. The new Bluetooth service hasn't run on a board yet, its stored keys aren't protected, and its cryptography packages haven't been independently audited.

## Quick Start

### Prerequisites

- Rust stable for the host crates; the firmware pins 1.101.0 in `firmware/rust-toolchain.toml`
- Bun, the `wasm32-unknown-unknown` Rust target and `wasm-bindgen-cli` (for the website, see `companion-app/README.md`)
- ESP32-C6 development board

### Building the Firmware

```bash
cd firmware
cargo build --release
```

This build works with the button and with phones over Bluetooth. For Apple Home as well, add the `matter` feature:

```bash
cargo build --release --features matter
```

The lock saves its keys and phones in a flash partition of their own, so install it with the table in `firmware/partitions.csv`. `cargo run --release` does that. After a change of table, erase the whole flash first.

Until the thumb-turn switches are fitted, add `bench-assumed-position` to either build (`--features bench-assumed-position`, or `--features matter,bench-assumed-position`). It assumes every move succeeds, so use it only on the bench. Without it and without switches, each move is reported as a jam, and the button only ever asks to lock.

### Running the Website

```bash
cd companion-app
bun install --frozen-lockfile
bun run wasm
bun run dev:demo   # with a pretend lock; "bun run dev" uses a real one
```

### Building Both

```bash
# Core tests (from the repository root)
cargo test --all-features --package smart-lock-core

# Firmware cross-build
(cd firmware && cargo build --release)

# Website checks and build
(cd companion-app && bun run wasm && bun run check && bun run lint && bun run test && bun run build)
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

## License

MIT
