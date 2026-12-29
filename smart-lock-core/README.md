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
use smart_lock_core::{ButtonEvent, ButtonTracker};

let mut button = ButtonTracker::new();
button.update(false, 0);

// Down at 1000 ms, up again at 1120 ms
assert_eq!(button.update(true, 1_000), Some(ButtonEvent::Pressed));
assert_eq!(
    button.update(false, 1_120),
    Some(ButtonEvent::ShortPress { held_ms: 120 })
);
```

## Testing

Run the test suite:

```bash
cargo test
```

All tests run on the host machine - no embedded hardware required!

## Modules

- `controller` - The only code that may start a movement
- `permission` - Who may lock and unlock
- `position` - Thumb-turn switches to lock position
- `button` - What a press of the inside button means
- `access` - Phones: pairing, keys, sessions and the encrypted store (`access` feature)
- `ble` - Names and numbers of the Bluetooth service
- `setup_code` - The Matter setup code and how it is kept
- `matter` - Values Matter uses
- `lock_state` - Lock states in the companion app's protocol

## Adding New Modules

When adding business logic:

1. Create a new module in `src/`
2. Export it from `lib.rs`
3. Write comprehensive unit tests
4. Keep it hardware-agnostic

## License

See parent project.
