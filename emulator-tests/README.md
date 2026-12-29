# Emulator tests

These tests run the real Matter firmware without a board. Espressif's
[esp-emulator](https://github.com/espressif/esp-emulator) runs the same image
that would be flashed. The button, the servo, the thumb turn and its two
position switches are virtual parts. A Matter controller
([matter.js](https://github.com/project-chip/matter.js)) takes the place of the
home app, and pairs over emulated Bluetooth and Wi-Fi.

```bash
./run.sh            # build everything and run all tests
./run.sh bench      # only the home app tests
./run.sh switches   # only the position switch tests
```

GitHub runs both on every pull request (`.github/workflows/emulator_ci.yml`).

## What they cover

| File | Firmware build | Tests |
| --- | --- | --- |
| `test_home_app.py` | `matter,bench-assumed-position` | Pairing, locking, unlocking, repeated commands, a power cut, the 10-second reset, pairing again |
| `test_position_switches.py` | `matter` | Unknown position, confirmation, turning by hand, a jam, missing and contradicting switches |

The tests in a file share one emulated lock and run in order, so run whole files.

They can't show how Apple Home itself behaves, how good the radio is, or whether
the real servo is strong enough. Those still need the board. The DW3000 and the
PN532 are not emulated, so the firmware logs that it can't find them.

## Tools

Only Linux has been tried.

- Rust through rustup, with `rustup target add wasm32-unknown-unknown`. Cargo
  picks the firmware's own toolchain.
- Node 22, Bun and Python 3.13
- `cargo install --locked espflash@4.0.1 defmt-print@1.2.0`
- esp-emu 1.6.0:
  `curl -fsSL https://raw.githubusercontent.com/espressif/esp-emulator/v1.6.0/install.sh | sh -s -- --version 1.6.0`

Only one emulator can run at a time, because the paired lock always answers on
port 5540.

## When a test fails

`build/logs/<test file>-<number>/` holds the logs of a run:

- `lock.log`: what the firmware logged, with seconds since the start
- `home.log` and `home-reports.log`: the Matter controller, and what the lock told it
- `parts.jsonl`: every signal between the chip and the virtual parts
- `emulator.log`, `console.log`, `bluetooth.log`: the tools

To test an image you already have, call pytest yourself:
`build/venv/bin/python -m pytest --bench-elf <file> test_home_app.py`

## The parts

`board.json` says which part sits on which pin. If a pin changes, change it
there and in `test_position_switches.py`, which unplugs switches.

`parts/deadbolt` is the thumb turn, its motor and its switches as one part, so
the switches follow the real position and not the motor's signal.

| Pin | |
| --- | --- |
| `SERVO` | The servo signal |
| `LOCKED`, `UNLOCKED` | The switches. Low while on. Leave one out to unplug it |

| Setting, given like a pin | Default | |
| --- | --- | --- |
| `MIN_PULSE_US`, `MAX_PULSE_US` | 500, 2400 | Pulses at the two ends of the servo's travel |
| `TRAVEL_DEG` | 180 | The servo's travel |
| `DEG_PER_S` | 600 | How fast it turns |
| `LOCKED_AT_DEG`, `UNLOCKED_AT_DEG` | 0, 90 | Where the switches are |

It takes the inputs `lock` and `unlock` (turned by hand), `jam`, `free` and
`set:angle=<degrees>`, and shows `angle`, `locked`, `unlocked`, `driven`,
`moves` and `jammed`.

To replace the servo with another motor, replace `src/motor.rs`.
`cargo test` in `parts/deadbolt` tests the part itself.
