# Testing Strategy for Smart Lock Firmware

## Architecture

This project uses a **layered architecture** to enable proper testing:

```
┌─────────────────────────────────┐
│   Firmware (firmware/)          │
│   - Hardware-specific code      │
│   - ESP32-C6 HAL integration    │
│   - WiFi/BLE drivers            │
│   - Cannot use standard tests   │
└──────────┬──────────────────────┘
           │ depends on
           ▼
┌─────────────────────────────────┐
│   Core Library (smart-lock-core)│
│   - Business logic              │
│   - State machines              │
│   - Pure Rust (no_std)          │
│   - ✅ Standard unit tests work │
└─────────────────────────────────┘
```

## Testing the Core Library

The `smart-lock-core` library contains all testable business logic and supports standard Rust unit tests.

### Running Tests

```bash
cargo test --all-features --package smart-lock-core
```

### Writing Tests

Tests in the core library use standard Rust testing:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_my_logic() {
        let state = LockState::Locked;
        let new_state = state.apply_command(LockCommand::Unlock);
        assert_eq!(new_state, LockState::Unlocking);
    }
}
```

### Benefits of This Approach

1. **Fast tests** - No embedded toolchain required, runs on your development machine
2. **Standard tooling** - Works with `cargo test`, code coverage tools, IDEs, etc.
3. **Easy debugging** - Use standard debuggers and println debugging
4. **CI/CD friendly** - Runs in any CI environment without special hardware
5. **TDD workflow** - Write tests first, implement logic, then integrate with hardware

## Core Library Features

The core library is designed to be:

- **`no_std` compatible** - Works in embedded environments
- **Zero-cost abstractions** - No runtime overhead
- **Hardware-agnostic** - Business logic separated from hardware concerns
- **Well-tested** - Comprehensive unit test coverage

### Example: Lock State Machine

The `lock_state` module demonstrates the pattern:

```rust
// In smart-lock-core/src/lock_state.rs

pub enum LockState {
    Locked,
    Unlocked,
    Locking,
    Unlocking,
    Error,
}

impl LockState {
    pub fn apply_command(self, command: LockCommand) -> Self {
        // Pure logic, no hardware access
        match (self, command) {
            (LockState::Locked, LockCommand::Unlock) => LockState::Unlocking,
            // ... more state transitions
        }
    }
}

#[cfg(test)]
mod tests {
    // Standard unit tests
}
```

## Testing on Hardware

For hardware-specific code, you'll need to test on actual ESP32-C6 hardware:

1. **Build the firmware:**
   ```bash
   cd firmware
   cargo build
   ```

2. **Flash to device:**
   ```bash
   cargo run --release
   ```

3. **Manual testing:**
   - Observe defmt logs through the configured `probe-rs` runner
   - Verify hardware behavior
   - Test integration points

### Lock Controller Checklist

Build with `bench-assumed-position` until the thumb-turn switches are fitted, and keep the servo off any lock.

1. Power the board on. The servo must not move.
2. Press the button briefly. The first press locks, because the position is unknown. The next press unlocks.
3. Press twice quickly. The second press doesn't move the servo again, and the first move finishes.
4. Hold the button for 4 seconds and release it. The servo must not move.

### Matter Checklist

Install and show the log, from `firmware/`:

```bash
cargo run --release --no-default-features --features matter,bench-assumed-position
```

1. The log shows this lock's own pairing code and QR code. Save a copy for the label.
2. Pair in Apple Home and accept the "uncertified accessory" warning. The lock shows as "Bench lock".
3. Note how Apple Home shows the lock before its first move, while the position is unknown.
4. Lock and unlock from Apple Home, then with the button. Apple Home must follow the button. Lock again when it is already locked: Apple Home must not stay on "Locking".
5. Unplug the board for 10 seconds. The servo must not move at power-on, the log must show no pairing code, and Apple Home must work again without pairing.
6. Send a lock command during pairing, before the home is added, using a Matter test tool. It must be refused.
7. Copy the last `MEMORY` line.
8. Hold the button for 10 seconds. The servo must not move. After the restart, the log shows the same pairing code as before.

### BLE GATT Hardware Checklist

The BLE implementation is development-only and unauthenticated. Test with an isolated lock mechanism: any nearby client can currently write lock/unlock commands.

Using a BLE inspection client such as nRF Connect:

1. Confirm an advertisement named `SmartLock-XXXX` exposes service `12345678-1234-1234-1234-123456789abc`.
2. Connect and enumerate Status (`12345678-1234-1234-1234-123456789001`), Command (`12345678-1234-1234-1234-123456789002`), Response (`12345678-1234-1234-1234-123456789003`), and Logs (`12345678-1234-1234-1234-123456789004`).
3. Negotiate a larger ATT MTU before testing longer JSON or notifications. Commands must use one normal write; prepared/execute long writes are deliberately rejected.
4. Read Status, then subscribe to Status and Response notifications.
5. Write `{"cmd":"GetStatus"}` and confirm Response contains valid JSON. With the mechanism made safe, separately test `{"cmd":"Lock"}` and `{"cmd":"Unlock"}`.
6. Verify status notifications after state changes, clean reconnect after client disconnect, the five-minute idle timeout, and long-press connection override.
7. Record results explicitly. Until this checklist is completed on physical hardware, compilation and host transport tests do not establish BLE interoperability.

The full UUID and response contract is recorded in `openspec/changes/add-ble-gatt-service/specs/firmware-ble-gatt/spec.md`.

## Development Workflow

### 1. Design Phase
- Define interfaces and state machines
- Write example tests for expected behavior

### 2. Implementation Phase (TDD)
```bash
# Write a failing test
# Implement the feature
# Run tests
cargo test --all-features --package smart-lock-core

# Repeat until done
```

### 3. Integration Phase
```bash
cd ../firmware

# Import the tested logic
use smart_lock_core::LockState;

# Wire up to hardware
let mut state = LockState::Locked;
// ... use with actual hardware
```

### 4. Hardware Verification
- Flash to device
- Test with real hardware
- Debug any hardware-specific issues

## Adding New Features

When adding a new feature:

1. **Put business logic in `smart-lock-core`**
   - State machines
   - Algorithms
   - Data validation
   - Protocol parsing

2. **Put hardware code in `firmware`**
   - GPIO control
   - Network communication
   - Hardware timers
   - Peripheral drivers

3. **Write tests for core logic**
   - Unit tests for state transitions
   - Property tests for algorithms
   - Integration tests for protocols

## Testing Best Practices

### ✅ DO

- Put all testable logic in `smart-lock-core`
- Write comprehensive unit tests
- Use TDD when possible
- Test edge cases and error conditions
- Keep hardware interfaces minimal

### ❌ DON'T

- Write untested business logic in the firmware
- Mix hardware access with business logic
- Skip tests because "it's embedded"
- Test on hardware only

## Example Test Suite

```rust
// smart-lock-core/src/lock_state.rs

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lock_unlock_cycle() {
        let mut state = LockState::Locked;
        state = state.apply_command(LockCommand::Unlock);
        assert_eq!(state, LockState::Unlocking);
    }

    #[test]
    fn test_reset_from_any_state() {
        let states = [
            LockState::Unlocked,
            LockState::Error,
            LockState::Locking,
        ];

        for state in states {
            let result = state.apply_command(LockCommand::Reset);
            assert_eq!(result, LockState::Locked);
        }
    }

    #[test]
    fn test_invalid_transitions() {
        // Test that invalid commands are handled gracefully
        let state = LockState::Locked;
        let result = state.apply_command(LockCommand::Lock);
        assert_eq!(result, LockState::Locked);
    }
}
```

## CI/CD Integration

`.github/workflows/rust_ci.yml` deliberately separates host core checks, the host Tauri backend, and the embedded firmware. Run equivalent local checks with:

```bash
# Repository root: host-testable behavior
cargo build --release --package smart-lock-core
cargo clippy --all-features --package smart-lock-core -- -D warnings
cargo test --all-features --package smart-lock-core --no-fail-fast

# Embedded target and firmware-specific .cargo/config.toml
cd firmware
cargo build --release
cargo clippy -- -D warnings
cargo clippy --no-default-features --features matter -- -D warnings
```

The CI firmware size budget sums the ELF `text` and initialized `data` load footprint. It does not use the debug ELF's on-disk byte count, which includes debug and symbol metadata that is not flashed. Zero-initialized `bss` is RAM usage and is also excluded from the flash budget.

## Current Hardware Baseline

The GPIO0 button-to-GPIO22 servo lock/unlock path has been verified on ESP32-C6 hardware. BLE discovery, status, notifications, reconnect, the five-minute idle timeout, lock/unlock commands with servo movement, and the three-second button override have also been verified there. The DW3000 UWB module is detected, but ranging, NFC, and LED behavior still require their own hardware verification; successful compilation is not evidence that those integrations work electrically.

## Resources

- [Rust Embedded Book](https://rust-embedded.github.io/book/)
- [Testing no_std code](https://docs.rust-embedded.org/book/start/hardware.html)
- [ESP-RS Documentation](https://esp-rs.github.io/book/)

## Summary

This testing strategy provides:

- ✅ Fast, reliable unit tests for business logic
- ✅ Standard Rust tooling and workflow
- ✅ Clear separation of concerns
- ✅ Easy CI/CD integration
- ✅ Reduced need for hardware testing
- ✅ Better code quality through testability
