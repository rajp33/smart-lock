## ADDED Requirements

### Requirement: Saved Access Data

The lock SHALL save its private keys, the setup code, the enrolled phones, their secrets, roles and settings in flash, and SHALL keep them over a restart.

#### Scenario: Restart
- **WHEN** the lock loses and regains power
- **THEN** enrolled phones SHALL connect without pairing again

#### Scenario: Power lost while saving
- **WHEN** power is lost during a save
- **THEN** the lock SHALL start with either the complete old data or the complete new data

#### Scenario: Damaged record
- **WHEN** a stored record fails its integrity check
- **THEN** the lock SHALL NOT accept any phone from that record
- **AND** SHALL NOT open pairing by itself

### Requirement: First Start

The lock SHALL make its own keys and setup code at first start, using the hardware random source while a radio is on.

#### Scenario: Empty storage
- **WHEN** the lock starts with no saved keys
- **THEN** it SHALL make and save them
- **AND** print the setup QR code to the USB log at each start until a phone is enrolled

### Requirement: Honest Protection Status

Until a chip has its own burned-in storage key, the lock SHALL report that its stored keys are not protected.

#### Scenario: Development lock
- **WHEN** an enrolled phone reads the status of a lock without a burned-in key
- **THEN** the status SHALL say that stored keys are not protected

#### Scenario: No permanent change
- **WHEN** firmware from this change runs
- **THEN** it SHALL NOT write any of the chip's permanent fuses

### Requirement: USB Reset

Erasing the lock over USB SHALL replace the lock's keys and the setup code, so that earlier phones, invites and codes stop working.

#### Scenario: Lock given away
- **WHEN** the lock has been erased over USB and started again
- **THEN** phones enrolled before SHALL be refused
- **AND** the old setup code SHALL be refused
