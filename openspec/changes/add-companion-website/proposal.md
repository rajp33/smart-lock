# Change: Add the companion website

**Change ID:** `add-companion-website`
**Depends on:** `add-ble-authentication` (the Bluetooth service, sessions and messages)

## Why

The lock now answers only enrolled phones, and the only phone side is a command-line test tool. Raj chose a website instead of the planned Tauri app on 2026-12-28, and approved building it from the reviewed screens on 2026-12-29.

## What Changes

- **A website in `companion-app/`** that pairs with the lock, locks and unlocks it, shows its position and activity, and manages devices. It has no server of its own: the browser talks to the lock over Bluetooth.
- **The lock's own handshake code**, compiled for the browser from `smart-lock-core`. Nothing about the security is written twice.
- **A simulated lock** for a demo and for the tests. It is left out of the real website.
- **REMOVED: the Tauri starter app** in `companion-app/src-tauri/`, which had no lock features.

## Not in this change

- Screens that the lock has no messages for: setting up the servo and sensors, the list of parts, the door position and the light test. They come with the firmware that answers them.
- Choosing the final web address and putting the website online. Keys belong to one address, so moving later means pairing every device again.
- iPhones. No iPhone browser has Bluetooth, so they use Apple Home.
- Replacing the setup code and renaming devices, which the lock already supports.

## Impact

- **New spec:** `companion-website`
- **Code:** `companion-app/` (rewritten), the new crate `companion-app/wasm/`, `Cargo.toml`, CI, `lefthook.yml`
- **New dependencies:** `wasm-bindgen` and `qr` in the website; `@playwright/test` for its tests

## Done when

1. Every scenario in the spec that needs no hardware passes against the simulated lock.
2. Pairing, locking and unlocking work from Chrome on Raj's Mac with the real board.
