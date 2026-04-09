# Firmware BLE GATT Service

BLE GATT server for companion app communication with the smart lock device.

## ADDED Requirements

### Requirement: BLE Advertising

The firmware SHALL advertise over BLE when no client is connected.

#### Scenario: Device discovery
- **WHEN** the device boots and BLE is initialized
- **THEN** it SHALL advertise with name "SmartLock-XXXX" where XXXX is the last 4 hex digits of MAC address
- **AND** include the custom service UUID in advertisement data

#### Scenario: Advertising stops on connection
- **WHEN** a BLE client connects successfully
- **THEN** advertising SHALL stop
- **AND** resume when the client disconnects

---

### Requirement: GATT Service Structure

The firmware SHALL expose a custom GATT service with UUID `12345678-1234-1234-1234-123456789abc`.

#### Scenario: Service discovery
- **WHEN** a BLE client performs service discovery
- **THEN** the custom service SHALL be visible
- **AND** contain four characteristics: Status, Command, Response, and Logs

#### Scenario: Characteristic UUIDs
- **WHEN** a client enumerates characteristics
- **THEN** Status UUID SHALL be `12345678-1234-1234-1234-123456789001`
- **AND** Command UUID SHALL be `12345678-1234-1234-1234-123456789002`
- **AND** Response UUID SHALL be `12345678-1234-1234-1234-123456789003`
- **AND** Logs UUID SHALL be `12345678-1234-1234-1234-123456789004`

---

### Requirement: Status Characteristic

The Status characteristic SHALL provide current device state as JSON.

#### Scenario: Read status
- **WHEN** a client reads the Status characteristic
- **THEN** it SHALL receive JSON containing `components` (ComponentStatus) and `lock_state` (LockState)

#### Scenario: Status notification on lock change
- **WHEN** the lock state changes (locked/unlocked)
- **AND** a client has subscribed to Status notifications
- **THEN** the client SHALL receive a notification with updated status

#### Scenario: Status notification on component change
- **WHEN** a component availability changes (detected/lost)
- **AND** a client has subscribed to Status notifications
- **THEN** the client SHALL receive a notification with updated status

---

### Requirement: Command Characteristic

The Command characteristic SHALL accept JSON commands from the companion app.

#### Scenario: GetStatus command
- **WHEN** a client writes `{"cmd":"GetStatus"}` to the Command characteristic
- **THEN** the Response characteristic SHALL contain the current device status
- **AND** a notification SHALL be sent if the client is subscribed

#### Scenario: Lock command
- **WHEN** a client writes `{"cmd":"Lock"}` to the Command characteristic
- **AND** the servo component is available
- **THEN** the servo SHALL move to the locked position
- **AND** the Response characteristic SHALL contain `{"result":"ok"}`

#### Scenario: Lock command without servo
- **WHEN** a client writes `{"cmd":"Lock"}` to the Command characteristic
- **AND** the servo component is NOT available
- **THEN** the Response characteristic SHALL contain `{"result":"error","code":"ComponentUnavailable"}`

#### Scenario: Unlock command
- **WHEN** a client writes `{"cmd":"Unlock"}` to the Command characteristic
- **AND** the servo component is available
- **THEN** the servo SHALL move to the unlocked position
- **AND** the Response characteristic SHALL contain `{"result":"ok"}`

#### Scenario: Invalid command format
- **WHEN** a client writes malformed JSON to the Command characteristic
- **THEN** the Response characteristic SHALL contain `{"result":"error","code":"InvalidParameter"}`

---

### Requirement: Response Characteristic

The Response characteristic SHALL provide command execution results.

#### Scenario: Read response
- **WHEN** a client reads the Response characteristic
- **THEN** it SHALL receive the result of the most recent command

#### Scenario: Response notification
- **WHEN** a command completes execution
- **AND** a client has subscribed to Response notifications
- **THEN** the client SHALL receive a notification with the response

---

### Requirement: Logs Characteristic

The Logs characteristic SHALL stream firmware log messages to subscribed clients.

#### Scenario: Log subscription
- **WHEN** a client subscribes to Logs notifications
- **THEN** the client SHALL receive subsequent log messages

#### Scenario: Log format
- **WHEN** a log message is generated
- **AND** a client is subscribed to Logs
- **THEN** the notification SHALL contain UTF-8 encoded log text

#### Scenario: No logs without subscription
- **WHEN** no client is subscribed to Logs notifications
- **THEN** log messages SHALL NOT be sent over BLE (to conserve bandwidth)

---

### Requirement: Connection Management

The firmware SHALL manage BLE connections with support for connection override.

#### Scenario: First connection accepted
- **WHEN** no client is connected
- **AND** a client attempts to connect
- **THEN** the connection SHALL be accepted

#### Scenario: Connection override via physical button
- **WHEN** a client is already connected
- **AND** a user holds the physical button for 3+ seconds (long press)
- **THEN** the existing connection SHALL be terminated
- **AND** advertising SHALL resume to allow a new connection

#### Scenario: Idle connection timeout
- **WHEN** a client is connected
- **AND** no BLE activity occurs for 5 minutes (no reads, writes, or notifications)
- **THEN** the connection SHALL be terminated
- **AND** advertising SHALL resume

#### Scenario: Clean disconnect
- **WHEN** a connected client disconnects gracefully
- **THEN** the firmware SHALL resume advertising within 1 second
- **AND** accept new connections
