## ADDED Requirements

### Requirement: Protected Keys

The website SHALL keep its signing keys in the browser in a form that scripts can't export, and SHALL use the lock's full handshake without a weaker alternative.

#### Scenario: Browser without ML-DSA
- **WHEN** the browser can't make ML-DSA-65 keys
- **THEN** the website SHALL ask for a browser update
- **AND** SHALL NOT offer to pair

#### Scenario: Reload
- **WHEN** a paired browser opens the website again
- **THEN** it SHALL connect with the same keys, after at most one click

#### Scenario: Code from another address
- **WHEN** something tries to load a script from another address
- **THEN** the page's own policy SHALL block it

### Requirement: Pairing

The website SHALL pair with the setup code or an invite, and SHALL check that the chosen lock belongs to the code before it sends any key or signature.

#### Scenario: Setup code after the button
- **WHEN** the button was held and the person gives the setup code, a name and the right lock
- **THEN** the browser SHALL become an owner and show the lock

#### Scenario: Another lock
- **WHEN** the chosen lock's keys don't match the code
- **THEN** the website SHALL say so and stop

#### Scenario: Not open
- **WHEN** the lock isn't open for new devices
- **THEN** the website SHALL explain how to open it

#### Scenario: Invite link
- **WHEN** a device opens an invite's link
- **THEN** the code SHALL be filled in and removed from the address bar

### Requirement: Honest Position

The website SHALL show the lock as locked or unlocked only when the lock says so.

#### Scenario: Turning
- **WHEN** the lock is turning
- **THEN** the website SHALL show that, and not the end position

#### Scenario: Stopped partway
- **WHEN** the lock reports that a movement wasn't confirmed, also twice in a row
- **THEN** the website SHALL show "Not locked" and offer to try again

#### Scenario: Turned by hand
- **WHEN** someone uses the key or thumb turn
- **THEN** the website SHALL show the new position without a reload

#### Scenario: Position not measured
- **WHEN** the lock doesn't say that sensors measure its position
- **THEN** the website SHALL say that the position is assumed

#### Scenario: Connection lost while turning
- **WHEN** the connection ends after a press and before the lock confirms
- **THEN** the website SHALL say that it doesn't know the result

### Requirement: Check Before Unlocking

Each device SHALL be able to ask for Touch ID or similar before it unlocks. The setting SHALL be off at first.

#### Scenario: Check fails
- **WHEN** the setting is on and the person doesn't pass the check
- **THEN** the lock SHALL stay locked

#### Scenario: Locking
- **WHEN** the setting is on and the person locks the door
- **THEN** no check SHALL be needed

### Requirement: Device Management

Owners SHALL be able to see, add and remove devices on the website.

#### Scenario: Add
- **WHEN** an owner makes a code and another device uses it
- **THEN** the other device SHALL work at once, with the role that the owner chose

#### Scenario: Remove
- **WHEN** an owner removes a device that is connected
- **THEN** that device SHALL show that it has no access

#### Scenario: Added with the setup code
- **WHEN** a device was added with the setup code since an owner last connected
- **THEN** the website SHALL tell that owner

#### Scenario: Member
- **WHEN** a member uses the website
- **THEN** it SHALL offer locking and unlocking, and SHALL NOT offer the activity or the device list
