# Change: Show the lock in Apple Home and control it over Matter

**Change ID:** `add-matter-door-lock`

## Why

The Matter light test paired with Apple Home over Wi-Fi, switched from an iPhone and reconnected after a power cut (`matter-light-test/README.md`). The next step is a real door lock in place of the light.

Today any code in the firmware can move the servo, the lock reports "locked" half a second after a move without checking, and it moves to locked at start-up. Those three things must change before a home app is allowed to control a door.

## What Changes

- **One way to move the lock.** The button, Apple Home and later the Bluetooth app and phone keys all go through one permission check and one lock controller in `smart-lock-core`. Nothing else can reach the servo.
- **Position from sensors.** The reported state comes from two position switches on the thumb turn. If a move isn't confirmed in time, the lock reports a jam instead of guessing.
- **No movement at start-up.** This applies to every build.
- **A Matter door lock over Wi-Fi** with lock, unlock, state, a jam alert and a record of what caused each change.
- **A random setup code for each lock**, in place of the public test code.
- **A 10-second button hold** erases the home pairings and never moves the lock.
- **The open Bluetooth service is left out of Matter builds.** It has no authentication. It stays in the default development build until the Bluetooth authentication change removes it.

## Not in this change

- Phone keys and walk-up unlock (Aliro), PIN codes, auto-lock and a door-open sensor
- The new Bluetooth service and its phone list
- The servo mount, the free-play coupling and changing the servo settings
- Encrypting flash storage, which comes last because it is permanent

## Impact

- **New specs:** `lock-control`, `firmware-matter-lock`
- **Code:** `smart-lock-core` (new permission, position and controller modules), `firmware/src/components/servo.rs`, `button.rs`, `registry.rs`, `firmware/src/bin/main.rs`, new `firmware/src/matter/`, workspace `Cargo.toml`, CI size limit and `deny.toml`
- **Behavior change:** the lock no longer moves to locked when it powers on
- **Related changes:** `add-wifi-http-api` must use the same permission check before it offers lock control. The Bluetooth authentication change plugs its phones into this check.

## Done when

1. Apple Home pairs with the board as a lock using that board's own setup code.
2. Lock and unlock from Apple Home move the unloaded servo on the bench.
3. Turning the thumb-turn sensors by hand updates Apple Home.
4. A blocked move shows as jammed, not locked.
5. Power-on never moves the servo.
