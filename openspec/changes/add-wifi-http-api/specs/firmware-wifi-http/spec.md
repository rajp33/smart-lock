## ADDED Requirements

### Requirement: WiFi Soft-AP Mode

The firmware SHALL start in Soft-AP mode when no WiFi credentials are saved, enabling initial device configuration without requiring external network access.

#### Scenario: Device boots without saved credentials
- **GIVEN** no WiFi credentials are stored in NVS
- **WHEN** the device boots
- **THEN** the device SHALL create a WiFi access point with SSID "SmartLock-XXXX-Setup" where XXXX is derived from MAC address
- **AND** the device SHALL assign itself IP address 192.168.4.1
- **AND** the device SHALL run a DHCP server for connecting clients

#### Scenario: Client connects to Soft-AP
- **GIVEN** the device is in Soft-AP mode
- **WHEN** a client connects to the WiFi network
- **THEN** the device SHALL assign an IP address via DHCP
- **AND** the HTTP server SHALL be accessible at 192.168.4.1:80

---

### Requirement: WiFi Station Mode

The firmware SHALL connect to a user-configured WiFi network when credentials are available, enabling integration with home networks.

#### Scenario: Device boots with saved credentials
- **GIVEN** valid WiFi credentials are stored in NVS
- **WHEN** the device boots
- **THEN** the device SHALL attempt to connect to the configured network
- **AND** the device SHALL retry connection up to 5 times on failure
- **AND** the device SHALL fall back to Soft-AP mode after all retries fail

#### Scenario: Successful station connection
- **GIVEN** the device has valid WiFi credentials
- **WHEN** the device successfully connects to the network
- **THEN** the device SHALL obtain an IP address via DHCP
- **AND** the HTTP server SHALL be accessible on the assigned IP

#### Scenario: Network disconnection
- **GIVEN** the device is connected in station mode
- **WHEN** the WiFi network becomes unavailable
- **THEN** the device SHALL attempt to reconnect automatically
- **AND** the device SHALL fall back to Soft-AP mode after 5 failed reconnection attempts

---

### Requirement: WiFi Credential Storage

The firmware SHALL persist WiFi credentials in non-volatile storage, enabling automatic reconnection after power cycles.

#### Scenario: Save new credentials
- **GIVEN** the device receives a WiFi configuration command
- **WHEN** the command contains valid SSID and password
- **THEN** the device SHALL store the credentials in NVS with integrity checksum
- **AND** the device SHALL trigger a reconnection to the new network

#### Scenario: Load credentials on boot
- **GIVEN** valid credentials exist in NVS
- **WHEN** the device boots
- **THEN** the device SHALL load and verify the credentials
- **AND** the device SHALL use them to connect in station mode

#### Scenario: Corrupted credentials
- **GIVEN** the NVS contains corrupted data (checksum mismatch)
- **WHEN** the device boots
- **THEN** the device SHALL treat this as "no credentials"
- **AND** the device SHALL start in Soft-AP mode
- **AND** the device SHALL log a warning about corrupted storage

---

### Requirement: HTTP Server Core

The firmware SHALL provide an HTTP server for REST API access when WiFi is connected.

#### Scenario: HTTP server startup
- **GIVEN** WiFi is connected (Soft-AP or Station mode)
- **WHEN** the HTTP server starts
- **THEN** the server SHALL listen on port 80
- **AND** the server SHALL accept up to 2 simultaneous connections

#### Scenario: Request routing
- **GIVEN** the HTTP server is running
- **WHEN** a client sends a request to a known endpoint
- **THEN** the server SHALL route the request to the appropriate handler
- **AND** the server SHALL return a JSON response

#### Scenario: Unknown endpoint
- **GIVEN** the HTTP server is running
- **WHEN** a client requests an unknown path
- **THEN** the server SHALL return HTTP 404 status
- **AND** the server SHALL return `{"result":"error","code":"not_found"}`

---

### Requirement: Health Check Endpoint

The firmware SHALL provide a health check endpoint for verifying device availability.

#### Scenario: Health check request
- **GIVEN** the HTTP server is running
- **WHEN** a client sends GET /api/health
- **THEN** the server SHALL return HTTP 200
- **AND** the server SHALL return `{"status":"ok","version":"<firmware-version>"}`

---

### Requirement: Status Endpoint

The firmware SHALL provide a status endpoint returning current component and lock state, matching the BLE GetStatus command.

#### Scenario: Status request
- **GIVEN** the HTTP server is running
- **WHEN** a client sends GET /api/status
- **THEN** the server SHALL return HTTP 200
- **AND** the server SHALL return JSON with `components` and `lock_state` fields
- **AND** the response format SHALL match the BLE GATT status characteristic format

---

### Requirement: Lock Control Endpoints

The firmware SHALL provide endpoints to lock and unlock the door via HTTP.

#### Scenario: Lock command via HTTP
- **GIVEN** the HTTP server is running
- **AND** a servo is detected
- **WHEN** a client sends POST /api/lock
- **THEN** the servo SHALL move to the locked position
- **AND** the server SHALL return `{"result":"ok"}`

#### Scenario: Unlock command via HTTP
- **GIVEN** the HTTP server is running
- **AND** a servo is detected
- **WHEN** a client sends POST /api/unlock
- **THEN** the servo SHALL move to the unlocked position
- **AND** the server SHALL return `{"result":"ok"}`

#### Scenario: Lock command without servo
- **GIVEN** the HTTP server is running
- **AND** no servo is detected
- **WHEN** a client sends POST /api/lock or POST /api/unlock
- **THEN** the server SHALL return `{"result":"error","code":"component_unavailable"}`

---

### Requirement: WiFi Configuration Endpoint

The firmware SHALL provide an endpoint to configure WiFi credentials.

#### Scenario: Configure WiFi credentials
- **GIVEN** the HTTP server is running
- **WHEN** a client sends POST /api/wifi/config with `{"ssid":"MyNetwork","password":"secret"}`
- **THEN** the device SHALL save the credentials to NVS
- **AND** the device SHALL return `{"result":"ok"}`
- **AND** the device SHALL attempt to connect to the new network

#### Scenario: Invalid WiFi configuration
- **GIVEN** the HTTP server is running
- **WHEN** a client sends POST /api/wifi/config with missing ssid field
- **THEN** the server SHALL return `{"result":"error","code":"invalid_parameter"}`

---

### Requirement: Servo Calibration Endpoints

The firmware SHALL provide endpoints for servo angle control and position calibration.

#### Scenario: Set servo angle
- **GIVEN** the HTTP server is running
- **AND** a servo is detected
- **WHEN** a client sends POST /api/servo/angle with `{"angle":90}`
- **THEN** the servo SHALL move to the specified angle (0-180)
- **AND** the server SHALL return `{"result":"ok"}`

#### Scenario: Save calibration positions
- **GIVEN** the HTTP server is running
- **AND** a servo is detected
- **WHEN** a client sends POST /api/servo/calibrate with `{"locked":45,"unlocked":145}`
- **THEN** the device SHALL save these positions to NVS
- **AND** subsequent lock/unlock commands SHALL use these positions
- **AND** the server SHALL return `{"result":"ok"}`

#### Scenario: Invalid angle
- **GIVEN** the HTTP server is running
- **WHEN** a client sends POST /api/servo/angle with `{"angle":200}`
- **THEN** the server SHALL return `{"result":"error","code":"invalid_parameter"}`

---

### Requirement: LED Color Endpoint

The firmware SHALL provide an endpoint to control the status LED color.

#### Scenario: Set LED color
- **GIVEN** the HTTP server is running
- **AND** an LED is detected
- **WHEN** a client sends POST /api/led/color with `{"r":255,"g":0,"b":0}`
- **THEN** the LED SHALL display the specified RGB color
- **AND** the server SHALL return `{"result":"ok"}`

#### Scenario: Set LED color without LED
- **GIVEN** the HTTP server is running
- **AND** no LED is detected
- **WHEN** a client sends POST /api/led/color
- **THEN** the server SHALL return `{"result":"error","code":"component_unavailable"}`

---

### Requirement: BLE and WiFi Coexistence

The firmware SHALL support simultaneous BLE GATT and WiFi HTTP communication without degradation.

#### Scenario: Concurrent BLE and WiFi commands
- **GIVEN** a BLE client is connected
- **AND** an HTTP client sends a request
- **WHEN** both interfaces receive commands simultaneously
- **THEN** the device SHALL process both commands without deadlock
- **AND** both interfaces SHALL receive valid responses

#### Scenario: Radio resource sharing
- **GIVEN** BLE and WiFi are both active
- **WHEN** high-frequency communication occurs on both interfaces
- **THEN** the device SHALL maintain acceptable latency on both interfaces
- **AND** neither interface SHALL starve the other

---

### Requirement: Error Handling

The firmware SHALL return consistent error responses for all HTTP endpoints.

#### Scenario: Malformed JSON
- **GIVEN** the HTTP server is running
- **WHEN** a client sends a POST request with invalid JSON body
- **THEN** the server SHALL return `{"result":"error","code":"invalid_parameter","message":"invalid JSON"}`

#### Scenario: Server error
- **GIVEN** the HTTP server is running
- **WHEN** an internal error occurs during request processing
- **THEN** the server SHALL return `{"result":"error","code":"internal_error"}`
- **AND** the server SHALL log the error via defmt
