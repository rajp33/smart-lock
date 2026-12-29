#!/bin/sh
# Compile the lock's handshake for the browser, and a simulated lock for the
# demo and the tests.
set -eu
cd "$(dirname "$0")"

make_package() {
  cargo build --release --package lock-web --target wasm32-unknown-unknown $2
  wasm-bindgen --target web --remove-name-section --remove-producers-section \
    --out-dir "src/lib/generated/$1" --out-name lock \
    ../target/wasm32-unknown-unknown/release/lock_web.wasm
}

make_package phone ""
make_package simulator "--features simulator"
