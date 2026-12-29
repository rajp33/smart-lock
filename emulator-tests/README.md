# Emulator tests

These tests run the real Matter firmware without a board. Espressif's
[esp-emulator](https://github.com/espressif/esp-emulator) runs the same image
that would be flashed. The button, the servo, the thumb turn and its two
position switches, the NFC reader and the UWB radio are virtual parts. A Matter controller
([matter.js](https://github.com/project-chip/matter.js)) takes the place of the
home app, and pairs over emulated Bluetooth and Wi-Fi.

```bash
./run.sh            # build everything and run all tests
./run.sh bench      # only the home app tests
./run.sh switches   # only the position switch, NFC and UWB tests
```

GitHub runs both on every pull request (`.github/workflows/emulator_ci.yml`).

## What they cover

| File | Firmware build | Tests |
| --- | --- | --- |
| `test_home_app.py` | `matter,bench-assumed-position` | Pairing, locking, unlocking, repeated commands, a power cut, the 10-second reset, pairing again |
| `test_position_switches.py` | `matter` | Unknown position, confirmation, turning by hand, a jam, missing and contradicting switches |
| `test_radio_boards.py` | `matter` | Finding the NFC reader and the UWB radio, cards coming and going, running without either board |

The tests in a file share one emulated lock and run in order, so run whole files.

They can't show how Apple Home itself behaves, how good the radio is, or whether
the real servo is strong enough. Those still need the board. The UWB radio can't
measure a distance yet, because the firmware doesn't either.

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

`parts/pn532` is the NFC reader, on `SDA` and `SCL`. The input `card` holds a
card to it, `card:<UID in hex, 4 or 7 bytes>` holds a certain one, and `remove`
takes it away. It shows `card` and `waiting`. It knows the commands the firmware
sends and answers any other with the PN532's error frame. It has no phones, no
reading or writing of card contents, and answers without the real one's delay.

`parts/dw3000` is the UWB radio, on `SCK`, `MOSI`, `MISO`, `CS` and `RST`. It has
the device number of a DW3000, keeps what is written to its registers, and
forgets it on a reset. It shows `in-reset` and `resets`. Missing are the radio
itself, the interrupt line, fast commands, masked writes and the clock's lock
bit, so `dw3000-ng` can start it but not configure it for ranging.

`cargo test` in `parts` tests the parts themselves.
