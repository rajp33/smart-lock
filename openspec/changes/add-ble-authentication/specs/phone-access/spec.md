## ADDED Requirements

### Requirement: Enrolled Phones Only

The lock SHALL accept commands over Bluetooth only from a phone that is enrolled and has proved it in the current session. Before that it SHALL reveal nothing except its advertisement and, while pairing is open, its public keys.

#### Scenario: Enrolled phone connects
- **WHEN** an enrolled phone completes the handshake with its phone secret and both signatures
- **THEN** the lock SHALL accept the session and send the phone's role and the lock's status

#### Scenario: Unknown phone
- **WHEN** a phone that isn't enrolled tries to connect outside pairing
- **THEN** the lock SHALL end the connection without saying why

#### Scenario: Only one signature is right
- **WHEN** either the ML-DSA signature or the P-256 signature is wrong or missing
- **THEN** the lock SHALL refuse the session

#### Scenario: Command before the handshake
- **WHEN** a client sends a command without an accepted session
- **THEN** the lock SHALL ignore the command and end the connection

### Requirement: Quantum-Safe Session

Every session SHALL combine ML-KEM-768 with X25519 for its keys, and SHALL require both an ML-DSA-65 and a P-256 signature over that session's handshake. There SHALL be no fallback to a weaker handshake.

#### Scenario: Fake lock
- **WHEN** a phone connects to a device that lacks either of the real lock's two private keys
- **THEN** the handshake SHALL fail on the phone before it sends its signatures

#### Scenario: Signature from another session
- **WHEN** a signature made for one session is presented in another
- **THEN** the lock SHALL refuse it

#### Scenario: Different protocol version
- **WHEN** the two sides use different protocol versions
- **THEN** the handshake SHALL fail

#### Scenario: Replayed or altered message
- **WHEN** a message arrives twice, out of order or changed
- **THEN** the lock SHALL end the session
- **AND** SHALL NOT act on the message

### Requirement: Pairing With the Setup Code

The lock SHALL enroll a phone by setup code only within 60 seconds after the inside button was held for 3 seconds. The phone SHALL become an owner at once.

#### Scenario: Button and right code
- **WHEN** the button has opened the pairing window and a phone presents the right setup code
- **THEN** the lock SHALL enroll it as an owner and close the window

#### Scenario: Right code without the button
- **WHEN** a phone presents the right setup code and no pairing window is open
- **THEN** the lock SHALL refuse it

#### Scenario: Button with a wrong code
- **WHEN** the pairing window is open and a phone presents a wrong setup code
- **THEN** the lock SHALL refuse it
- **AND** the window SHALL stay open for the rest of its 60 seconds

#### Scenario: Owners are told
- **WHEN** a phone was enrolled by setup code and another owner next connects
- **THEN** the lock SHALL tell that owner which phone was added

### Requirement: Invites

An owner SHALL be able to create an invite for one more phone, with the role owner or member. An invite SHALL work once, for up to 10 minutes, and SHALL be kept only in working memory.

#### Scenario: Invite used
- **WHEN** a new phone presents a valid invite
- **THEN** the lock SHALL enroll it with the invite's role
- **AND** the invite SHALL stop working

#### Scenario: Invite expired or used before
- **WHEN** a phone presents an invite after 10 minutes, after a restart or after it was used
- **THEN** the lock SHALL refuse it

### Requirement: Roles

The lock SHALL enforce roles itself, whatever the website shows. Members SHALL be able to lock, unlock and see the status. Owners SHALL also be able to add, rename and remove phones, change settings, replace the setup code and read logs.

#### Scenario: Member tries to add a phone
- **WHEN** a member asks to create an invite
- **THEN** the lock SHALL refuse

#### Scenario: Last owner
- **WHEN** someone asks to remove the only owner
- **THEN** the lock SHALL refuse

#### Scenario: List is full
- **WHEN** 16 phones are enrolled and another tries to enroll
- **THEN** the lock SHALL refuse and say that the list is full

### Requirement: Removing a Phone

Removing a phone SHALL take effect at once and SHALL NOT need contact with that phone.

#### Scenario: Removed while connected
- **WHEN** an owner removes a phone that is connected
- **THEN** the lock SHALL end that phone's session
- **AND** refuse any request from it that was still waiting

### Requirement: Replacing the Setup Code

An owner SHALL be able to replace the setup code. Phones that are already enrolled SHALL keep working.

#### Scenario: Old code after a replacement
- **WHEN** the setup code has been replaced and someone uses the old one with the button
- **THEN** the lock SHALL refuse it

### Requirement: Unlock Token

An unlock over Bluetooth SHALL carry a token that the lock issued to that session. A token SHALL work once and for 3 seconds. Being near the lock SHALL never unlock it over Bluetooth.

#### Scenario: Unlock with a fresh token
- **WHEN** an enrolled phone sends unlock with a token issued less than 3 seconds ago
- **THEN** the lock SHALL submit the request to the shared permission check, with the token's issue time as the start time

#### Scenario: Delayed unlock
- **WHEN** an unlock arrives more than 3 seconds after its token was issued
- **THEN** the servo SHALL NOT move

#### Scenario: Token used twice or in another session
- **WHEN** a token has been used, or was issued to a different session
- **THEN** the lock SHALL refuse the unlock

#### Scenario: Lock command
- **WHEN** an enrolled phone sends lock without a token
- **THEN** the lock SHALL submit it to the shared permission check

### Requirement: Touch ID or Face ID Setting

Each phone SHALL have a setting, off by default, that requires a fresh check of the person before an unlock. The lock SHALL verify the check itself.

#### Scenario: Setting on, person verified
- **WHEN** the setting is on and the phone returns a valid passkey signature over the lock's challenge, showing that the person was verified
- **THEN** the lock SHALL issue the unlock token

#### Scenario: Setting on, no check
- **WHEN** the setting is on and a token is requested without a valid passkey signature
- **THEN** the lock SHALL refuse the token

#### Scenario: Turning it off
- **WHEN** a phone asks to turn its own setting off
- **THEN** the lock SHALL require the same check first

#### Scenario: Managing phones
- **WHEN** an owner's phone has the setting on and asks to add or remove a phone
- **THEN** the lock SHALL require the same check first
