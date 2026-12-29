# Design: Bluetooth authentication

## Context

- All Rust, on the ESP32-C6. Matter, Wi-Fi and Bluetooth share its memory and one processor core.
- `add-matter-door-lock` provides the permission check and the lock controller. This change adds enrolled phones to that check as a source.
- Decided by Raj on 2026-12-28: use ML-KEM and ML-DSA, keep the setup code on the lock, make Touch ID or Face ID a setting, add no waiting period after pairing, and burn the storage key into the chip last.

## Goals / Non-Goals

- Goals: only enrolled phones can do anything, attacks are tested before the door, and the same tested code runs in the lock, the test tool and the website.
- Non-goals: everything listed under "Not in this change" in `proposal.md`.

## Decisions

### Handshake

| Step | Contents | Bytes |
| --- | --- | --- |
| Lock keys (pairing only, readable before the handshake) | ML-KEM-768 and X25519 public keys | 1,216 |
| Hello | One-time keys, ML-KEM ciphertext, 8-byte phone id (left out when pairing) | 2,328, or 2,320 when pairing |
| Reply | One-time keys, ML-KEM ciphertext | 2,320 |
| Prove (everyday) | ML-DSA-65 and P-256 signatures | 3,389 |
| Enroll (pairing) | Both public keys, both signatures, name up to 24 bytes, platform | up to 5,399 |
| Enrolled (pairing) | New phone secret and role | 49 |

- The pattern is `hybridNKpsk2` from `clatter`, with AES-256-GCM and SHA-256.
- The pre-shared key is the phone's 32-byte secret on everyday connections, and the setup code or invite when pairing.
- The phone signs `smartlock/1 auth` or `smartlock/1 enroll`, followed by the handshake hash. Both signatures must be right.
- The phone id is the first 8 bytes of the SHA-256 of both public keys.
- The version is part of what both sides must agree on, so a changed version fails instead of falling back.

**Why both kinds of cryptography:** the authors of `clatter`, `ml-kem` and `ml-dsa` say their code hasn't been independently audited. If one has a mistake, X25519 and P-256 still protect the door today.

**Alternatives considered:** Bluetooth's own pairing (weak control over it from a browser, and no quantum safety), and classic Noise with a pre-shared key (resists quantum computers for privacy, but Raj chose the standard methods).

### QR codes

The setup code and an invite each hold a version, a 32-byte SHA-256 fingerprint of the lock's two public keys, and a 32-byte random code. The phone reads the full public keys from the lock and stops if the fingerprint doesn't match.

### Unlocking

1. The phone asks for a token. If its Touch ID setting is on, the lock first sends a challenge, and the phone returns a passkey signature over it.
2. The lock returns a random token, tied to that session, good once and for 3 seconds.
3. The phone sends unlock with the token. The request goes to the shared permission check, with the time the token was issued as its start time.

Locking needs no token, because a delayed lock command lets nobody in.

For the passkey, the lock checks the challenge, the website's address, that the person was verified, and the P-256 signature. A challenge is good once and for 30 seconds.

### Bluetooth service

| Part | UUID | Use |
| --- | --- | --- |
| Service | `4db54a1d-8b4d-4962-9026-9c064f60ffd4` | Advertised, with a flag while pairing is open |
| To lock | `c275b3a7-4aeb-4042-8393-bf288f73925f` | Write |
| From lock | `ee8d4c6f-1c23-4e72-a829-d77853079987` | Notify |

The advertisement carries one byte of manufacturer data under company number `0xFFFF`, set aside for tests. Its lowest bit is set while a new phone can pair.

The radio can advertise one thing at a time. While no home is paired, Matter and the phones take turns of 3 seconds, and a home app that connects keeps its turn until it leaves.

Each write or notification starts with one byte: the message type and whether more pieces follow. Inside the encryption, commands stay JSON. `smart-lock-core/src/access/request.rs` lists them.

### Where the code lives

`smart-lock-core` holds the handshake, message pieces, phone list, roles, pairing window, tokens and storage records, all without hardware. `firmware` supplies the radio, random numbers, time and flash. Random keys are made only after a radio is on, because the chip's generator is truly random only then.

### Flash

The lock's record and its 16 phone records each have two 4 KB sectors in a partition named `phones` (`firmware/partitions.csv`). A new record goes into the sector that isn't in use, and counts only once its header is written, which happens last. The default Matter storage has only 24 KB, too little for 16 phones with ML-DSA keys.

### Memory and timing

Measured on the board on 2026-12-28 (`experiments/pq-handshake-memory`):

| Step | Time | Stack | Heap |
| --- | --- | --- | --- |
| Handshake | 0.13 s | 67,208 bytes | 13,000 bytes |
| ML-DSA-65 check | 0.04 s | 43,128 bytes | 49,752 bytes |
| P-256 check | 0.11 s | 5,064 bytes | none |

Measured on an emulated board on 2026-12-29, with the whole firmware, while a Matter controller paired over Wi-Fi, two phones watched and a third connected again and again:

| Memory | Size | Never used |
| --- | --- | --- |
| Heap | 167,936 bytes | 32,220 bytes |
| Main stack | 37,640 bytes | 15,036 bytes |
| Calculation stack | 61,440 bytes | 14,424 bytes |

- Only one handshake runs at a time. Others wait inside their 10-second limit.
- The calculations run in their own lower-priority thread, so the button, the servo and Matter keep working.
- They need an exception from the 1,024-byte stack limit in `firmware/.clippy.toml`, limited to that one module.
- **Limit:** at least 30 KB of heap must stay free at the worst moment with Matter, Wi-Fi and three phones connected.

If the limit isn't met, change these in order: split the handshake into smaller steps, refuse new handshakes while Matter is pairing, then use ML-DSA-44. Stop and ask Raj before anything else.

## Risks / Trade-offs

- **Memory.** On the emulated board, the limit is met by about 2 KB. → Measure it again on the real board, and before adding features.
- **A visitor indoors who finds the setup code can add a phone.** Raj accepted this. → Owners see a notice at their next connection, can remove the phone and can replace the code.
- **Website keys sit in browser storage**, not in a security chip. → Scripts can't export them, but malware on that computer might copy the browser's files.
- **Stored keys on the lock aren't protected yet.** → The lock reports it, and the website shows a warning until the last step.
- **Unaudited cryptography packages.** → Pin exact versions, keep the classic methods, and test against the published NIST examples.
- **`trouble-host` 0.8 and the radio package expect different Bluetooth interface versions.** → Reuse the small adapter that the Matter light test proved on the board.

## Migration Plan

1. Core code and attack tests on a computer.
2. The new service and storage on the bench, with the Mac test tool.
3. Remove the open service and `bleps` in the same pull request that turns the new service on, so no build has both.

There are no enrolled phones to migrate. To go back, install the earlier firmware. That brings the open service back, so only do it on the bench.

## Open Questions

- How long do about 8 KB take over Bluetooth from Chrome on a Mac and on Android? The target from connect to accepted is under one second.
