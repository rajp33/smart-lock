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
cd smart-lock-core
cargo test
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
   cargo espflash flash --monitor
   ```

3. **Manual testing:**
   - Observe defmt logs via RTT
   - Verify hardware behavior
   - Test integration points

## Development Workflow

### 1. Design Phase
- Define interfaces and state machines
- Write example tests for expected behavior

### 2. Implementation Phase (TDD)
```bash
cd smart-lock-core

# Write a failing test
# Implement the feature
# Run tests
cargo test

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

GitHub Actions example:

```yaml
name: Test

on: [push, pull_request]

jobs:
  test-core:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v2
      - uses: actions-rs/toolchain@v1
        with:
          toolchain: stable
      - name: Run core library tests
        run: cd smart-lock-core && cargo test

  build-firmware:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v2
      - uses: actions-rs/toolchain@v1
        with:
          toolchain: stable
          target: riscv32imac-unknown-none-elf
      - name: Build firmware
        run: cd firmware && cargo build
```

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
