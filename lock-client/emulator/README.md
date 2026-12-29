# Testing phones on an emulated board

Runs the real firmware in [Espressif's emulator](https://github.com/espressif/esp-emulator) and connects test phones to it over virtual Bluetooth. It needs no board and no Bluetooth hardware.

It can't show the real radio, real timing, or what macOS does. Those stay on the board checklist in `firmware/TESTING.md`.

## Set up

Install `esp-emu` 1.6.0, `espflash`, `defmt-print` and Python with `bumble` 0.0.236. Then build a bench firmware and make one image of it, from `firmware/`:

```bash
cargo build --release --features matter,bench-assumed-position
ELF=target/riscv32imac-unknown-none-elf/release/smart-lock
espflash save-image --chip esp32c6 --merge --flash-size 8mb \
  --partition-table partitions.csv $ELF lock.bin
```

## Run

Each in its own terminal, in this order:

```bash
python bridge.py
esp-emu --chip esp32c6 --firmware lock.bin --elf $ELF --save-state \
  --ble-hci tcp:127.0.0.1:9544 --net user,mdns-nat=yes --gdb 3333 \
  --control-tcp 127.0.0.1:5556 --cosim-tcp 127.0.0.1:5590
python log.py 3333 $(readelf -sW $ELF | awk '$8=="_SEGGER_RTT"{print $2}') | defmt-print -e $ELF
```

Phones then use the bridge, up to four at once:

```bash
cargo run -p lock-client -- --via 127.0.0.1:9600 pair <setup code from the log>
cargo run -p lock-client -- --via 127.0.0.1:9600 --as second pair <invite>
```

- **Button:** the emulator's `tools/cosim-tcp.py 5590 press --pin 0 --ms 3600` holds it for 3.6 seconds.
- **Power cut:** send `en low`, then `en high`, to port 5556. `--save-state` keeps the flash in the image file.
- **Home app:** a Matter controller can use port 9545 as its Bluetooth radio.

The emulated clock can run several percent slow, so `attack` allows 10% more time for the lock to hang up.
