# Matter light test

A bench test for the ESP32-C6: a pretend light that joins Apple Home over Wi-Fi using Rust Matter. It shows whether Rust Matter works with a phone on this board before any lock code depends on it.

- It **replaces the lock firmware** until you put that back (steps below).
- The light exists only as log lines. No output pins are driven, so the servo, NFC reader and UWB radio stay idle.
- It uses Matter's public test identity and a public pairing code. Never use it on a real lock.
- It is a separate Cargo workspace, so its unreleased dependencies stay out of the lock's `Cargo.lock`. CI and `cargo deny` don't cover it.

Status: run on the ESP32-C6 board on 2026-12-28. Results are at the end.

## Install

With USB unplugged, disconnect the servo. The test doesn't use the UWB board either: check that its power wire is fully seated in the right socket, or remove all of its wires from the ESP32, including both ends of the power wire.

Then connect the board by USB and run, from the repository root on the Mac:

```bash
git fetch origin claude/project-thread-044cxu
git switch claude/project-thread-044cxu
cd matter-light-test
cargo build --release                 # the first build takes a few minutes
probe-rs erase --chip esp32c6         # wipes the board, including the lock firmware
cargo run --release                   # installs the test and shows its log
```

## Test

The phone must be on the 2.4 GHz Wi-Fi network you want the light to join, with Bluetooth on.

1. Unplug the Apple TV.
2. In Apple Home, add an accessory and scan the QR code in the log, or type the code `3497-011-2332`. Accept the "uncertified accessory" warning.
3. If pairing fails, plug the Apple TV back in and try again. Note which way worked.
4. Switch the light in Apple Home. The log shows `LIGHT IS ON` and `LIGHT IS OFF`.
5. With the Apple TV unplugged, switch it again from the phone at home.
6. Unplug the board for 10 seconds and plug it back in. Check that Apple Home can switch it again without pairing.
7. Restart the Wi-Fi router and check the same.
8. Copy the last `MEMORY` line from the log. If the log stopped, show it again with:

   ```bash
   probe-rs attach --chip esp32c6 target/riscv32imac-unknown-none-elf/release/matter-light-test
   ```

To forget all pairings and start over, hold the lock's button (GPIO0) for 10 seconds.

## Put the lock firmware back

Remove the light from Apple Home first. Then stop the log with Ctrl-C and run, from the repository root:

```bash
git switch main
git pull
probe-rs erase --chip esp32c6         # also clears the saved Wi-Fi password and pairings
cd firmware
cargo run --release
```

The lock firmware is back when its log appears. Unplug USB before you reconnect the servo or the UWB board.

## What to look for

| Check | Good result |
| --- | --- |
| Pairs over Wi-Fi | Yes, ideally with the Apple TV unplugged |
| Works at home without the Apple TV | Yes |
| Reconnects after a power cut and a router restart | Yes, without pairing again |
| Program size | 2,066,832 bytes when built on 2026-12-28 (`llvm-size`, text + data). Fits twice in 8 MB, but nearly fills the lock firmware's 2,097,152-byte CI limit on its own |
| Free memory | At least 60 KB for the lock, plus about 90 KB for the planned Bluetooth handshake |

## Results, 2026-12-28

Run with an iPhone on iOS 27 and the Apple TV on.

| Check | Result |
| --- | --- |
| Pairs with Apple Home over Wi-Fi | Passed, in about 11 seconds |
| Switches from Apple Home | Passed, 7 switches logged |
| Reconnects after a power cut | Passed, without pairing again |
| Reconnects after a router restart | Not tested |
| Pairs or works without the Apple TV | Not tested |
| Free heap (of 100 KB) | 26,588 bytes at the lowest, during pairing; about 50,000 once paired, with Bluetooth off |
| Main stack never used | 165,864 of 180,448 bytes |

The heap alone is too small for the planned Bluetooth handshake. The unused stack is RAM a later build could give to the heap, so there is room, but that hasn't been tried.

Adapted from the `light_wifi_persistent` example in [rs-matter-embassy](https://github.com/sysgrok/rs-matter-embassy) (MIT OR Apache-2.0).
