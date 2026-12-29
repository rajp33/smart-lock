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

## On the board, beside Matter

`matter/` runs the handshake beside a pretend Matter light, joined Wi-Fi and an always-on
Bluetooth stack with room for three phones. The handshake has a low-priority thread of its
own. It drives no output pins, but it replaces the firmware on the board and saves its Matter
pairing in the board's settings storage.

1. Unplug the servo. Connect the board by USB and run:

   ```bash
   cd experiments/pq-handshake-memory/matter
   probe-rs erase --chip esp32c6         # wipes the board, including old pairings
   cargo run --release
   ```

2. In Apple Home, add the light with the code `3497-011-2332` and accept the warning.
3. Wait for `Phones can connect now`. In another terminal, serve this folder and open the page
   in Chrome:

   ```bash
   cd experiments/pq-handshake-memory
   python3 -m http.server 8123 --bind 127.0.0.1
   # then open http://localhost:8123/phone-test.html
   ```

4. Press the button on the page and choose `PQ test`. Copy the `RESULT` lines.
5. Save the last `MEMORY` line from the log. The heap must never have less than 30,720 bytes
   free, and the longest delay must be under 50,000 us.
6. Remove the light from Apple Home, erase the board and install the lock firmware again.

## What the first board test does not cover

`board/` runs the handshake with less around it. These parts are left to `matter/`:

- A real Wi-Fi connection with traffic, or Matter. Wi-Fi only scans.
- Phones connected over Bluetooth. Bluetooth only advertises, with room for three.
- The time to send about 8 KB over Bluetooth.

## Test keys

The files in `vectors/` hold public test keys made from a fixed seed. Never use them in a
real lock. To make them again:

```bash
cargo run --release --example make_vectors
```
