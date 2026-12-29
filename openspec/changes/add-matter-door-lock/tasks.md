# Tasks: Matter door lock

**Change ID:** `add-matter-door-lock`

Raj approves the proposal before task 1.1, and each install on the board.

## 1. Lock rules in `smart-lock-core`

- [x] 1.1 Add the position module: switch readings, debounce, settled position, faults
- [x] 1.2 Add the permission check: sources, identities, actions, deny reasons
- [x] 1.3 Add the lock controller: movements, confirmation, jam, manual changes, recorded results
- [x] 1.4 Add unit tests for every scenario in `lock-control`
- [x] 1.5 Add the state, event-source and operating-mode mapping used by Matter, with tests

## 2. Move the current firmware onto the rules

- [x] 2.1 Make the servo reachable only through the controller
- [x] 2.2 Send the button and the existing Bluetooth commands through the check
- [x] 2.3 Remove the start-up movement
- [x] 2.4 Add the position-switch inputs and the `bench-assumed-position` feature
- [ ] 2.5 Board test of the default build with `bench-assumed-position`, since no switches are fitted: button, Bluetooth commands, no movement at power-on
  - 2026-12-28: the button and power-on passed, judged from the log because the servo was unplugged. Bluetooth commands not tested yet.

## 3. Matter

- [x] 3.1 Pin the Matter and Embassy commits, add the `matter` feature, and check `cargo deny`
- [ ] 3.2 Rebuild the default firmware with those pins and repeat the 2.5 board test (same run and same gap as 2.5)
- [x] 3.3 Move unused stack to the heap and measure memory. Stop and report if the design's memory limit isn't met
- [x] 3.4 Write the door lock handler: attributes, lock, unlock, operating mode, events
- [x] 3.5 Add the setup code, pairing window and 10-second reset
- [x] 3.6 Leave the open Bluetooth service out of Matter builds
- [x] 3.7 Build and lint both variants in CI, with a 3,670,016-byte limit for Matter builds

## 4. Bench test with Apple Home (servo unloaded)

- [x] 4.1 Pair with the board's own setup code, then lock and unlock
- [ ] 4.2 Check that power-on and a 10-second reset don't move the servo
  - 2026-12-28: power-on passed, from the log. The reset is not tested yet.
- [x] 4.3 Check that a restart keeps the pairing and that pairing stays closed
- [ ] 4.4 Check that a lock command sent during pairing is refused
- [x] 4.5 Record how Apple Home shows an unknown position: as "Unlocked"

## 5. With the thumb-turn switches fitted

- [ ] 5.1 Build without `bench-assumed-position`
- [ ] 5.2 Turn by hand and check that Apple Home follows
- [ ] 5.3 Block a movement and check the jam alert
- [ ] 5.4 Unplug a switch and check that the lock never reports locked
- [ ] 5.5 Tune the debounce and time limits, and record them in `design.md`

## 6. Finish

- [ ] 6.1 Update `README.md`, `firmware/TESTING.md` and `openspec/project.md`
- [ ] 6.2 Validate with `openspec validate add-matter-door-lock --strict`
