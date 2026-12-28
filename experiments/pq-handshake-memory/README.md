# Handshake memory test

Checks whether the proposed ML-KEM and ML-DSA handshake fits in the ESP32-C6's memory
while Wi-Fi and Bluetooth are running, and how long the lock's share takes. This is test
code, not product code. It is separate from the firmware's workspace and changes nothing
in it.

## On a computer

```bash
cd experiments/pq-handshake-memory
cargo test --release
```

This runs the normal case and the attacks: a wrong phone secret, a fake lock, a replay,
and a signature from another session.

## On the board

The test drives no output pins, so the servo does not move. It stores nothing. It replaces
the firmware on the board until you install the lock firmware again.

1. Unplug the servo.
2. Connect the board by USB and run:

   ```bash
   cd experiments/pq-handshake-memory/board
   cargo run --release
   ```

3. Wait for the line that starts with `RESULT`. There are 20 rounds. Save all the output.
4. Press Ctrl+C, then install the lock firmware again:

   ```bash
   cd ../../../firmware
   cargo run --release
   ```

`RESULT: PASS` means every check gave the right answer with both radios on. Before relying
on it, also read:

- `free` on the `end` line: the heap left over
- `most ever used` on the `end` line: the fullest the heap has been since the start
- `free at the deepest point`: the main stack left over
- `slowest connection`: the lock's calculation time, without sending anything over Bluetooth

If the output stops with a panic about memory, the test does not fit as it is.

## What it does not cover

- A real Wi-Fi connection with traffic, or Matter. Wi-Fi only scans.
- Phones connected over Bluetooth. Bluetooth only advertises, with room for three.
- The time to send about 8 KB over Bluetooth.

## Test keys

The files in `vectors/` hold public test keys made from a fixed seed. Never use them in a
real lock. To make them again:

```bash
cargo run --release --example make_vectors
```
