# Tasks: Bluetooth authentication

**Change ID:** `add-ble-authentication`

Raj approves the proposal before task 1.1, and each install on the board.

## 1. Check that everything fits together

- [x] 1.1 Move unused stack to the heap in the firmware, and split the handshake into smaller steps
- [ ] 1.2 Run the handshake on the board beside Matter, Wi-Fi and Bluetooth, and record the free memory
- [ ] 1.3 Time an everyday connection over Bluetooth from Chrome on a Mac, including about 8 KB of messages
- [ ] 1.4 Stop and report to Raj if the memory limit in `design.md` isn't met after its listed steps

## 2. Shared code in `smart-lock-core`

- [x] 2.1 Add the handshake and session, checked against published ML-KEM and ML-DSA examples
- [x] 2.2 Add message types, splitting into pieces and size limits
- [x] 2.3 Add the phone list, roles, pairing window and invites
- [x] 2.4 Add unlock tokens and the passkey check
- [x] 2.5 Add storage records with a version, integrity check and safe replacement
- [x] 2.6 Add enrolled phones as a source in the shared permission check
- [x] 2.7 Add a test for every scenario in `phone-access` and `lock-storage` that needs no hardware
- [x] 2.8 Run damaged and random messages through the message parser

## 3. Firmware

- [x] 3.1 Add `trouble-host` 0.8 with the adapter proved in the Matter light test, and check `cargo deny`
- [x] 3.2 Add flash storage and first-start key creation, with the fixed development key
- [x] 3.3 Add the service, three connections and the connection limits
- [x] 3.4 Run the calculations in their own lower-priority thread
- [x] 3.5 Add the 3-second pairing hold and extend the 10-second reset
- [x] 3.6 Remove the open service and `vendor/bleps`, and their CI steps
- [x] 3.7 Share one Bluetooth server between Matter pairing and this service

## 4. Mac test tool

- [x] 4.1 Add a small command-line client that pairs, locks, unlocks and manages phones
- [x] 4.2 Add the attacks: unknown phone, wrong code, used invite, replay, delay, damaged and oversized messages, silent client

- [x] 4.3 Run section 5 on an emulated board first (`lock-client/emulator/`)

## 5. Board test (servo unloaded)

- [ ] 5.1 Pair, lock, unlock, invite, rename and remove
- [ ] 5.2 Run every attack from 4.2
- [ ] 5.3 Connect two phones while a third joins by invite, and press the button during a handshake
- [ ] 5.4 Cut the power during pairing and during a save
- [ ] 5.5 Confirm that the old service is gone and that Matter still pairs and works
- [ ] 5.6 Record the lowest free memory with three phones, Wi-Fi and Matter

## 6. Finish

- [ ] 6.1 Update `README.md`, `firmware/TESTING.md`, `openspec/project.md` and `add-wifi-http-api`
- [ ] 6.2 Remove `experiments/pq-handshake-memory` once its tests live in `smart-lock-core`
- [ ] 6.3 Validate with `openspec validate add-ble-authentication --strict`

After this change, and before the lock goes on a real door: the website, then the permanent chip protection.
