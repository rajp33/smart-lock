# Change: Let only enrolled phones control the lock over Bluetooth

**Change ID:** `add-ble-authentication`
**Depends on:** `add-matter-door-lock`, sections 1 and 2 (the shared permission check and the lock controller)

## Why

Anyone in Bluetooth range can connect today and send `{"cmd":"Unlock"}`. The lock can't go on a real door until that ends. "Phone" below also means a computer using the companion website.

## What Changes

- **BREAKING: the open Bluetooth service is removed** from every build, together with the vendored `bleps` library. A new service answers only enrolled phones.
- **Enrolled phones.** Each phone has its own keys. The lock keeps up to 16, each an owner or a member. Only owners add, rename and remove phones, read logs and change settings.
- **Quantum-safe connections.** Every connection uses ML-KEM and ML-DSA together with X25519 and P-256, so breaking one kind isn't enough.
- **Pairing.** Holding the inside button for 3 seconds and scanning the setup code adds an owner at once. An owner can also create a one-time code for another phone.
- **Unlocking takes a tap.** Being nearby never unlocks over Bluetooth. A captured or delayed unlock does nothing.
- **Touch ID or Face ID as a setting** for each phone, off by default. The lock checks it, not only the website.
- **Three phones connected at once**, through the `trouble-host` library that Matter also uses.
- **Reset.** The 10-second button hold also erases all phones.
- **Stored keys** use their final format, but they are not protected yet, and the lock says so.

## Not in this change

- The website itself. It gets its own change and uses the service defined here.
- Burning the storage key into the chip and requiring signed firmware. Raj decided on 2026-12-28 to do that last, when the software is polished, because it is permanent.
- Walk-up unlock, guest schedules and an iPhone app. iPhones use Apple Home, because no iPhone browser supports Web Bluetooth.

## Impact

- **New specs:** `phone-access`, `firmware-ble-secure`, `lock-storage`
- **Replaces:** the whole `firmware-ble-gatt` spec from `add-ble-gatt-service`. That change isn't archived yet, so this one adds new specs instead of removing the old ones. When both are archived, delete `firmware-ble-gatt`.
- **Code:** `smart-lock-core` (new modules for sessions, phones, pairing and storage records), `firmware/src/ble/` (rewritten), `firmware/src/components/button.rs`, `firmware/src/bin/main.rs`, a new Mac test tool, `vendor/bleps` (removed), `deny.toml` and CI
- **New dependencies:** `clatter`, `ml-dsa`, `p256`, `trouble-host`
- **Related changes:** `add-wifi-http-api` must not offer lock control, settings or logs until it uses these sessions.

## Done when

1. An unknown phone, a wrong setup code, a used or expired invite and a removed phone are all refused on the real board.
2. A recorded, altered or delayed unlock does nothing.
3. No scan or connection finds the old service.
4. Two enrolled phones can stay connected while a third joins by invite.
5. The memory limit in `design.md` is met with Matter, Wi-Fi and Bluetooth running together.
