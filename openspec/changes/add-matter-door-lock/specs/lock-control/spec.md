## ADDED Requirements

### Requirement: Single Path to the Servo

Every lock or unlock request SHALL pass through one permission check and one lock controller. No button, radio or protocol code SHALL command the servo directly.

#### Scenario: Allowed request
- **WHEN** a source asks to lock or unlock and the check allows it
- **THEN** the controller SHALL start one movement
- **AND** record the source and result

#### Scenario: Denied request
- **WHEN** the check denies a request
- **THEN** the servo SHALL NOT move
- **AND** the source SHALL receive the reason
- **AND** the denial SHALL be recorded

### Requirement: Shared Permission Check

The check SHALL decide from the request's source, identity, action and age, and from the lock's current state. It SHALL deny any request whose source has not proved its identity. The inside button counts as proved, because reaching it requires being indoors. The open Bluetooth service has no authentication, so it is accepted only in a development build that contains it.

#### Scenario: Request from a paired home
- **WHEN** a home that is paired with the lock and has permission to operate it asks to unlock
- **AND** no other rule denies it
- **THEN** the check SHALL allow the request

#### Scenario: Request during pairing
- **WHEN** a request arrives over a pairing session rather than from a paired home
- **THEN** the check SHALL deny it

#### Scenario: Open Bluetooth service
- **WHEN** a request comes from the unauthenticated Bluetooth service
- **THEN** the check SHALL deny it, unless this is a development build with that service enabled

#### Scenario: Late request
- **WHEN** more than 3 seconds have passed since the request's start time
- **THEN** the check SHALL deny it

#### Scenario: Start time
- **WHEN** a source can prove an earlier start than arrival, such as when the lock issued a one-use token
- **THEN** the age SHALL count from that start
- **AND** otherwise from when the lock received the request

#### Scenario: Identity removed while connected
- **WHEN** a phone or home proved its identity and was then removed, and asks over a connection that is still open
- **THEN** the check SHALL look up the identity again when it decides, and deny the request

#### Scenario: Request while moving
- **WHEN** a request arrives while the lock is moving the other way
- **THEN** the check SHALL deny it as busy
- **AND** the current movement SHALL continue

#### Scenario: Repeated request while moving
- **WHEN** a request that passes every other check asks for the movement already under way, as Apple Home does when it repeats a command
- **THEN** it SHALL succeed without driving the servo again
- **AND** SHALL NOT extend the movement's time limit

#### Scenario: Remote operation turned off
- **WHEN** the lock is in the "no remote operation" mode and a home app asks to lock or unlock over Matter
- **THEN** the check SHALL deny it
- **AND** the inside button and sources next to the door, such as a phone on Bluetooth, SHALL still work

#### Scenario: Reset in progress
- **WHEN** a request arrives while the lock is erasing its pairings
- **THEN** the check SHALL deny it

### Requirement: Position from Sensors

The reported position SHALL come from the thumb-turn switches and SHALL NOT be inferred from a command or elapsed time, except in a bench build.

#### Scenario: Lock command completes
- **WHEN** the servo moves to locked and the locked switch confirms it within the time limit
- **THEN** the position SHALL become locked

#### Scenario: Key or thumb turn used by hand
- **WHEN** the switches show a new position and no movement was requested
- **THEN** the reported position SHALL change to match
- **AND** the change SHALL be recorded as manual

#### Scenario: Between positions
- **WHEN** neither switch is on
- **THEN** the position SHALL be reported as not fully locked

#### Scenario: Conflicting or missing switches
- **WHEN** both switches are on, or no switches are fitted in a normal build
- **THEN** the position SHALL be unknown
- **AND** SHALL NOT be reported as locked
- **AND** the log SHALL say which switch is missing, or that they contradict each other

### Requirement: Jam Detection

The controller SHALL report a jam when a movement is not confirmed within the time limit.

#### Scenario: Movement blocked
- **WHEN** the target switch does not confirm a movement within the time limit
- **THEN** the controller SHALL stop driving the servo
- **AND** report a jam
- **AND** report the position the switches show
- **AND** SHALL NOT retry by itself

#### Scenario: Recovery
- **WHEN** a later movement is confirmed or the switches show a settled position
- **THEN** the jam SHALL clear

### Requirement: No Movement Without a Request

The lock SHALL move only in response to an allowed request.

#### Scenario: Power on
- **WHEN** the lock starts, restarts or recovers from a crash
- **THEN** the servo SHALL NOT move
- **AND** the position SHALL be read from the switches

#### Scenario: Button pressed while the position is unknown
- **WHEN** the button is pressed briefly and the position is unknown or between
- **THEN** the request SHALL be to lock

#### Scenario: Button still held when the lock starts
- **WHEN** the lock starts while the button is held, such as after a reset
- **THEN** that hold SHALL NOT count as a press, however soon the button is released

#### Scenario: Movement ends as another request arrives
- **WHEN** a movement is confirmed or gives up
- **THEN** the servo SHALL be released, and SHALL drive again only for a new allowed request

### Requirement: Bench Build Without Switches

A build SHALL assume a movement reached its target only when the `bench-assumed-position` feature is on, and SHALL make that visible.

#### Scenario: Bench build running
- **WHEN** a build with the feature starts
- **THEN** it SHALL log a warning at start-up and every minute that the position is assumed
- **AND** its Matter product name SHALL be "Bench lock"
- **AND** the position SHALL be unknown until the first movement finishes
