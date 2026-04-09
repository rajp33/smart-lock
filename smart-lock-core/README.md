# Smart Lock Core Library

Hardware-agnostic business logic for the smart lock system.

## Features

- **`no_std` compatible** - Works in embedded environments
- **Zero dependencies** - Pure Rust logic
- **Fully tested** - Comprehensive unit test coverage
- **Type-safe** - Compile-time guarantees for state transitions

## Usage

Add to your `Cargo.toml`:

```toml
[dependencies]
smart-lock-core = { path = "../smart-lock-core" }

# For embedded projects with defmt logging:
smart-lock-core = { path = "../smart-lock-core", features = ["defmt"] }
```

## Example

```rust
use smart_lock_core::{LockState, LockCommand};

let mut state = LockState::Locked;

// Start unlocking
state = state.apply_command(LockCommand::Unlock);
assert_eq!(state, LockState::Unlocking);

// Complete the transition
state = state.apply_command(LockCommand::Unlock);
assert_eq!(state, LockState::Unlocked);

// Check state
assert!(!state.is_locked());
```

## Testing

Run the test suite:

```bash
cargo test
```

All tests run on the host machine - no embedded hardware required!

## Modules

- `lock_state` - Lock state machine and commands

## Adding New Modules

When adding business logic:

1. Create a new module in `src/`
2. Export it from `lib.rs`
3. Write comprehensive unit tests
4. Keep it hardware-agnostic

## License

See parent project.
