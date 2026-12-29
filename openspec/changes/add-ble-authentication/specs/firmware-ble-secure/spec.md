## ADDED Requirements

### Requirement: Secure Bluetooth Service

The firmware SHALL offer one Bluetooth service, `4db54a1d-8b4d-4962-9026-9c064f60ffd4`, with one characteristic for writing to the lock and one for notifications from it.

#### Scenario: Finding the lock
- **WHEN** fewer than three clients are connected
- **THEN** the lock SHALL advertise this service
- **AND** show in the advertisement whether the pairing window is open

#### Scenario: Status and logs
- **WHEN** a client has no accepted session
- **THEN** it SHALL NOT be able to read the lock's status or logs

### Requirement: Open Service Removed

No build SHALL contain the unauthenticated service `12345678-1234-1234-1234-123456789abc`.

#### Scenario: Looking for the old service
- **WHEN** a client scans for or connects to the lock
- **THEN** it SHALL NOT find the old service or its characteristics

### Requirement: Several Connections

The firmware SHALL support three connected clients at once, with a separate session for each.

#### Scenario: Two phones connected
- **WHEN** two enrolled phones are connected and one unlocks
- **THEN** both SHALL receive the new status

#### Scenario: Two handshakes at once
- **WHEN** a second client starts a handshake while another is being calculated
- **THEN** the second SHALL wait its turn, within its own 10-second limit

### Requirement: Connection Limits

The firmware SHALL limit what a client can do before it is accepted, so that a stranger can't block the lock.

#### Scenario: Silent client
- **WHEN** a client hasn't completed the handshake 10 seconds after connecting
- **THEN** the lock SHALL disconnect it

#### Scenario: Idle session
- **WHEN** an accepted client sends nothing for 60 seconds
- **THEN** the lock SHALL disconnect it

#### Scenario: Oversized message
- **WHEN** a message is longer than its type allows, or longer than 5,399 bytes before acceptance
- **THEN** the lock SHALL disconnect the client without processing the message

#### Scenario: Repeated failures
- **WHEN** handshakes fail many times
- **THEN** enrolled phones SHALL still be able to connect
- **AND** the lock SHALL NOT lock everyone out

### Requirement: Lock Keeps Working During a Handshake

Handshake calculations SHALL NOT delay the inside button or a movement in progress by more than 50 ms.

#### Scenario: Button during a handshake
- **WHEN** the button is pressed while a handshake is being calculated
- **THEN** the lock SHALL respond as it does without a handshake

### Requirement: Button Gestures for Phones

The inside button SHALL open pairing after a 3-second hold and erase all phones after a 10-second hold. Neither SHALL move the lock.

#### Scenario: Three-second hold
- **WHEN** the button has been held for 3 seconds and is released before 10 seconds
- **THEN** the lock SHALL disconnect all clients and open the 60-second pairing window
- **AND** the light SHALL pulse blue

#### Scenario: Ten-second hold
- **WHEN** the button is held for 10 seconds
- **THEN** the lock SHALL erase every enrolled phone and invite along with the home pairings
- **AND** keep the lock's keys and the setup code
