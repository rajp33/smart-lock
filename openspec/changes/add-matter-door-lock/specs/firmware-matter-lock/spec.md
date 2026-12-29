## ADDED Requirements

### Requirement: Matter Door Lock Device

A firmware build with the `matter` feature SHALL present one Matter door lock over Wi-Fi, using Bluetooth only for pairing.

#### Scenario: Pairing with Apple Home
- **WHEN** a user adds an unpaired lock in Apple Home with its setup code
- **THEN** Apple Home SHALL show it as a lock

#### Scenario: Power cut
- **WHEN** a paired lock loses and regains power
- **THEN** it SHALL rejoin Wi-Fi and accept commands without pairing again

#### Scenario: Wi-Fi unavailable
- **WHEN** the home Wi-Fi is down
- **THEN** the inside button SHALL still lock and unlock
- **AND** the lock SHALL keep trying to rejoin
- **AND** SHALL NOT start its own Wi-Fi network

#### Scenario: Default build
- **WHEN** the firmware is built without the `matter` feature
- **THEN** it SHALL NOT start Matter

### Requirement: Lock and Unlock Commands

Matter lock and unlock commands SHALL be submitted to the shared permission check, and SHALL be accepted only as timed commands.

#### Scenario: Unlock from Apple Home
- **WHEN** a paired home sends an unlock command and the check allows it
- **THEN** the command SHALL succeed and the movement SHALL start

#### Scenario: Command denied
- **WHEN** the check denies a Matter command
- **THEN** the command SHALL return an error status
- **AND** the lock SHALL send an operation error event, unless the request came over a pairing session

#### Scenario: Already in position
- **WHEN** a paired home asks to lock a lock that its switches show as locked
- **THEN** the command SHALL succeed without moving the servo
- **AND** SHALL send the unchanged state to subscribed home apps, so none keeps waiting

### Requirement: Reported Lock State

The Matter lock state SHALL follow the controller's position and SHALL be sent to subscribed homes when it changes.

#### Scenario: State mapping
- **WHEN** the position is locked, unlocked, between or moving, or unknown
- **THEN** the Matter state SHALL be Locked, Unlocked, Not Fully Locked, or null respectively

#### Scenario: Command accepted but not finished
- **WHEN** a lock command has been accepted and not yet confirmed
- **THEN** the Matter state SHALL NOT be Locked

### Requirement: Events

The lock SHALL send Matter events that say what caused each change.

#### Scenario: Operation source
- **WHEN** the lock changes position
- **THEN** the event source SHALL be Remote for Matter, Button for the inside button, and Manual for a key or thumb turn

#### Scenario: Jam
- **WHEN** the controller reports a jam
- **THEN** the lock SHALL send a lock jammed alarm

### Requirement: No Remote Operation Mode

The lock SHALL support the Normal and No Remote Lock/Unlock operating modes.

#### Scenario: Mode kept over a power cut
- **WHEN** a home sets No Remote Lock/Unlock and the lock restarts
- **THEN** the mode SHALL still be set

#### Scenario: Saved mode is damaged
- **WHEN** the saved mode has a value that makes no sense
- **THEN** home apps SHALL NOT lock or unlock until one of them sets the mode again

### Requirement: Unique Setup Code

Each lock SHALL use its own random setup code. The public Matter test code SHALL NOT be used in a lock build.

#### Scenario: First start
- **WHEN** the lock starts with no saved setup code
- **THEN** it SHALL generate one from the hardware random source and save it
- **AND** print the pairing code and QR text to the USB log

#### Scenario: Later starts
- **WHEN** the lock starts with a saved setup code
- **THEN** it SHALL use the saved code
- **AND** print it only while no home is paired

### Requirement: Pairing Window

Matter pairing SHALL open only while no home is paired, for up to 15 minutes after start-up or a reset. A paired home MAY open pairing for another home app.

#### Scenario: Paired lock restarts
- **WHEN** a lock with a paired home restarts
- **THEN** pairing SHALL stay closed

### Requirement: Button Reset

Holding the inside button for 10 seconds SHALL erase all home pairings, saved Wi-Fi details and the operating mode, and SHALL keep the setup code.

#### Scenario: Ten-second hold
- **WHEN** the button is held for 10 seconds
- **THEN** the lock SHALL erase that data, restart and open pairing
- **AND** the servo SHALL NOT move

#### Scenario: Shorter hold
- **WHEN** the button is released between 3 and 10 seconds
- **THEN** no home pairing SHALL be erased
- **AND** the servo SHALL NOT move

#### Scenario: Hold while saved data can't be read
- **WHEN** the lock can't read its setup code at start-up and the button is held for 10 seconds
- **THEN** the lock SHALL erase all of Matter's saved data, including the setup code, and restart with a new setup code

### Requirement: No Unauthenticated Control

A build with the `matter` feature SHALL NOT include the unauthenticated Bluetooth command service.

#### Scenario: Scan for the open service
- **WHEN** a Bluetooth client looks for the open SmartLock service on a Matter build
- **THEN** it SHALL NOT find it
