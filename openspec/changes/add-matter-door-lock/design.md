# Design: Matter door lock

## Context

- The firmware is all Rust, and Matter runs over Wi-Fi (chosen and tested on 2026-12-28).
- `rs-matter` provides the Matter message types for a door lock but no lock behavior, so we write it.
- The Bluetooth authentication design asks for one shared permission check: each feature proves identity its own way, then asks the same check. This change creates it.
- The planned hardware has two Hall switches on the thumb turn, on GPIO20 and GPIO21. They aren't fitted yet.
- The servo library sends the servo to its center as soon as it is set up, so leaving out the start-up command isn't enough to keep the lock still. The firmware drives the output itself and sends nothing before the first allowed request. It also stops the pulses after each move.

## Goals / Non-Goals

- Goals: a trustworthy lock in Apple Home, logic that is tested on a computer first, and one check for every way of unlocking.
- Non-goals: everything listed under "Not in this change" in `proposal.md`.

## How a request flows

```
Button ─────────────┐
Apple Home (Matter) ┤
Bluetooth app *     ├─► permission check ─► lock controller ─► servo
Phone keys *        ┘                            ▲
                                                 │
                              thumb-turn position switches
* later changes
```

The controller publishes the position. Matter, the LED and later the app only read it.

## Decisions

### The check and the controller live in `smart-lock-core`

They have no hardware dependency, so every rule is unit tested. `firmware` only translates: Matter commands and button presses in, servo movements and switch readings out.

A request carries its source, who asked, the action and its start time. The start is arrival for Matter and the button. Bluetooth will use the moment the lock issued its one-use token, because a request can be held back over the air. The check looks up whether the identity is still enrolled each time it decides. The answer is allow, or deny with a reason. Bluetooth and phone keys add a source later without changing the rules for others.

### Matter decides who, the check decides whether

Matter already authenticates the home and checks its access level. The shared check then applies the lock's own rules. Two of them close gaps that Matter alone leaves:

- **No lock control during pairing.** A pairing session has full rights before any home is added, so anyone holding the setup code could unlock without joining. The check refuses requests that don't come from a paired home.
- **No late unlocks.** A request more than 3 seconds old is dropped. That matches the 3-second limit in the Bluetooth design.

Everyone in the Apple Home with control of accessories can unlock. The lock sees the home, not which person asked.

### Position comes from the switches

| Locked switch | Unlocked switch | Position |
| --- | --- | --- |
| On | Off | Locked |
| Off | On | Unlocked |
| Off | Off | Between |
| On | On | Fault, reported as unknown |
| Missing on either line | | Unknown |

The lock reads each line with a weak pull in both directions. A connected switch holds its level, and a line that follows the pull has no switch. This needs a switch that drives the line both ways: a push-pull output, or a resistor of about 10 kOhm to 3.3 V at the switch.

A reading must hold for 50 ms before it counts. A move has 2 seconds to be confirmed. Both are starting values to tune on the hardware.

Matter shows Locked, Unlocked, Not Fully Locked (between, or moving), or no value (unknown). Apple Home displays "no value" as unlocked (seen on the bench, iOS 27).

### Bench builds without switches are marked as such

The switches aren't fitted, but the Matter part can be tested before they arrive. A `bench-assumed-position` build feature treats a finished move as reaching its target. It logs a warning at start-up and every minute, and appears in Apple Home as "Bench lock". Builds without the feature report unknown when no switches are connected.

Alternative considered: always guess when switches are missing. Rejected, because a disconnected wire would then look like a locked door.

### Matter is a build feature at first

`firmware` gets a `matter` feature, off by default, so main keeps its current behavior while this is tested. The open Bluetooth service is a second feature, on by default, and a build with both fails, because both need the Bluetooth radio and the open service has no authentication.

Matter's pairing Bluetooth stops after pairing, which is `rs-matter`'s default. The later Bluetooth change replaces that with one shared Bluetooth server.

### Lock features offered

The simplest valid Matter lock: lock, unlock, state, and the events below. No PINs, users, schedules, or unlock-with-timeout. Unlock-with-timeout is left out because it locks again by itself, which is unsafe without a door sensor.

Matter also requires a "no remote operation" mode. When a home app sets it, the check refuses Matter lock and unlock, and the button still works. A phone on Bluetooth isn't affected, because it is next to the door. The setting is kept over a power cut.

`rs-matter-embassy` drops events by default, so the build turns on its event buffer.

### Setup code

The lock makes a random code and a random device number at first start, saves them, and prints the code and its QR text to the USB log for the label. A button reset keeps them. Erasing the board over USB replaces them. Until flash is encrypted, anyone who can read the chip can read the code.

## Risks / Trade-offs

- **Memory.** The light test had 26,588 bytes of heap free at the lowest, with 165,864 bytes of main stack unused. The Bluetooth handshake was measured on the board at up to 67,208 bytes of stack and 49,752 bytes of heap, 117 KB together. → Matter builds have a 200 KB heap instead of the light's 100 KB, and an 80 KB main stack. Measured on the board while pairing: at least 129,316 bytes of heap and 65,464 bytes of main stack stayed unused. Less the handshake's 117 KB, about 78 KB remains. The handshake's stack alone doesn't fit on the main stack, so it has to run on heap memory. Measure both running together with the Bluetooth change. Stop and report if less than 60 KB would remain.
- **Flash size.** The Matter build is about 1.75 MB, and the default build 1.16 MB. → The default limit stays at 2,097,152 bytes. Matter builds get 3,670,016 bytes (3.5 MB), which leaves room for two copies in 8 MB.
- **Long calculations.** Matter's calculations can hold the processor, so the lock might look at its switches late. → Time in which it couldn't look doesn't count toward the jam limit.
- **Damaged storage.** Matter can't start if its saved data can't be read. → The button keeps working, and a 10-second hold erases the saved homes.
- **Unreleased packages.** Matter needs exact commits of `rs-matter`, `rs-matter-embassy` and Embassy, and Cargo applies the Embassy versions to the whole workspace, including default builds. → Pin every commit, rebuild the default firmware, and repeat its board test before merging.
- **Not certified.** Apple Home shows an "uncertified accessory" warning.
- **Google.** Google Home blocks remote unlock for locks that don't require a PIN.

## Migration Plan

1. Core rules and tests, with no hardware change.
2. Move the button and current Bluetooth commands to the controller, and remove the start-up movement.
3. Add Matter behind its build feature and test on the bench.
4. Fit the switches and drop the bench feature.

To go back, build without the `matter` feature.

## Open Questions

- How does Apple Home show a lock with an unknown position?
- Are 50 ms and 2 seconds right for the real mechanism?
