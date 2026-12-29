#!/usr/bin/env bash
# Build the firmware and the virtual parts, then test them in the emulator.
#
#   ./run.sh            both firmware builds
#   ./run.sh bench      the build that assumes its position, with a home app
#   ./run.sh switches   the build that reads the position switches
#
# README.md lists the tools this needs.
set -euo pipefail
cd "$(dirname "$0")"

for build in "$@"; do
  case $build in
    bench | switches) ;;
    *) echo "unknown build: $build (use bench or switches)" >&2; exit 2 ;;
  esac
done
[ $# -gt 0 ] || set -- bench switches

for tool in cargo node bun python3 esp-emu espflash defmt-print; do
  command -v "$tool" >/dev/null || { echo "$tool is missing, see emulator-tests/README.md" >&2; exit 1; }
done

mkdir -p build
build=$PWD/build

echo "== Virtual parts"
part() { # name, manifest
  CARGO_TARGET_DIR=$build/parts cargo build --release --locked --target wasm32-unknown-unknown --manifest-path "$2"
  cp "$build/parts/wasm32-unknown-unknown/release/$1.wasm" "$build/"
}
for name in deadbolt dw3000 pn532; do
  part "$name" "parts/$name/Cargo.toml"
done
# The button is Espressif's own. It comes with the source of the part library.
library=$(cargo metadata --locked --format-version 1 --manifest-path parts/Cargo.toml |
  python3 -c 'import json, sys; print(next(p["manifest_path"] for p in json.load(sys.stdin)["packages"] if p["name"] == "esp-part"))')
part pushbutton "$(dirname "$library")/../examples/parts/pushbutton/Cargo.toml"

echo "== Home app and test tools"
(cd home && bun install --frozen-lockfile)
[ -x build/venv/bin/python ] || python3 -m venv build/venv
build/venv/bin/python -m pip install --quiet --disable-pip-version-check -r requirements.txt

firmware() { # name, features
  echo "== Firmware: $1"
  (cd ../firmware && CARGO_TARGET_DIR=$build/firmware cargo build --release --locked --no-default-features --features "$2")
  cp "$build/firmware/riscv32imac-unknown-none-elf/release/smart-lock" "$build/$1.elf"
}
options=()
for name in "$@"; do
  case $name in
    bench) firmware bench matter,bench-assumed-position ;;
    switches) firmware switches matter ;;
  esac
  options+=("--$name-elf" "$build/$name.elf")
done

echo "== Tests"
# Tests for a build that was not asked for are skipped.
build/venv/bin/python -m pytest "${options[@]}"
