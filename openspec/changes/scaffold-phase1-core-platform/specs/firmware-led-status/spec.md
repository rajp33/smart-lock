# Spec: Firmware - LED Status

**Capability:** `firmware/led-status`
**Change ID:** `scaffold-phase1-core-platform`

## Summary

Detection and control of an optional WS2812B RGB LED for visual status indication. When the LED is detected, it provides visual feedback for system state. When absent, status changes are logged to console instead.

## ADDED Requirements

### Requirement: LED GPIO configuration

The firmware MUST configure IO2 as a digital output for WS2812B data signal.

**Acceptance Criteria:**
- Uses `esp_hal::gpio::Output` on IO2
- Configured as push-pull output
- Initial state is LOW (LED off)

#### Scenario: Configure LED GPIO
**Given** the firmware is initializing GPIO
**When** configuring IO2 for LED output
**Then** it creates `Output::new(io.pins.gpio2, Level::Low)`

---

### Requirement: LED probe detection

The LED probe MUST attempt to initialize the WS2812B and detect if it responds.

**Acceptance Criteria:**
- Uses `smart_leds` crate with `ws2812_esp32_rmt_driver` or RMT peripheral
- Probe sends a brief test pattern (all zeros = off)
- Probe has 500ms timeout
- Success registers `ComponentId::Led` in the registry
- Failure logs info message and continues (LED is optional)

#### Scenario: LED probe with WS2812B connected
**Given** a WS2812B LED is connected to IO2
**When** LED probe runs
**Then** the probe succeeds
**And** `ComponentId::Led` is registered as available
**And** logs `info!("LED detected: WS2812B on IO2")`

#### Scenario: LED probe with no LED connected
**Given** no LED is connected to IO2
**When** LED probe runs with 500ms timeout
**Then** the probe returns `None` (no way to detect absence, but init should still work)
**And** logs `info!("LED initialized on IO2 (presence not verifiable)")`

---

### Requirement: Boot color sequence

When the LED is detected, the firmware MUST display a brief color sequence during boot.

**Acceptance Criteria:**
- Sequence: Red → Green → Blue → White → Off (or current status color)
- Each color displays for 200ms
- Total boot sequence is 1 second
- Sequence runs after LED probe succeeds
- Indicates successful LED detection to user

#### Scenario: LED boot sequence
**Given** the LED is detected during probe
**When** the boot sequence runs
**Then** the LED cycles through Red, Green, Blue, White
**And** the sequence completes in ~1 second
**And** logs `debug!("LED boot sequence complete")`

---

### Requirement: LED status indication API

The LED task MUST provide an API to set the LED color based on system status.

**Acceptance Criteria:**
- Function `set_color(r: u8, g: u8, b: u8)` sets raw RGB color
- Function `show_status(status: StatusIndication)` maps status to predefined color
- `StatusIndication` enum: `Idle` (dim white), `Active` (green), `Error` (red), `Pairing` (blue pulse)
- API is async-safe (can be called from other tasks)
- Updates the `LedStatus` in the component registry

#### Scenario: Set LED to error color
**Given** the LED is available
**When** calling `show_status(StatusIndication::Error)`
**Then** the LED displays solid red (255, 0, 0)

#### Scenario: Idle indication
**Given** the system is idle
**When** calling `show_status(StatusIndication::Idle)`
**Then** the LED displays dim white (32, 32, 32)

---

### Requirement: LED fallback logging

When the LED is not available, status indication calls MUST log to console instead.

**Acceptance Criteria:**
- `show_status()` checks LED availability first
- If unavailable, logs `info!("Status: <status_name>")` instead of lighting LED
- No error or panic when LED is missing
- Allows testing status logic without physical LED

#### Scenario: Status indication without LED
**Given** the LED was not detected during probe
**When** calling `show_status(StatusIndication::Active)`
**Then** logs `info!("Status indication: Active (LED unavailable)")`
**And** no attempt is made to write to GPIO

---

### Requirement: LED async task

The firmware MUST spawn an async task to handle LED updates without blocking other operations.

**Acceptance Criteria:**
- Task is an Embassy `#[embassy_executor::task]`
- Receives color commands via Embassy channel
- Handles pulsing animations (e.g., pairing mode)
- Updates `LedStatus` in registry after each color change
- Task only spawned if LED was detected

#### Scenario: Pairing mode animation
**Given** the LED is available and system enters pairing mode
**When** `show_status(StatusIndication::Pairing)` is called
**Then** the LED task starts blue pulsing animation
**And** animation continues until status changes

---

### Requirement: LED brightness limits

LED brightness MUST be limited to prevent excessive current draw during development.

**Acceptance Criteria:**
- Maximum brightness per channel is 128 (50% of max)
- API values are scaled: `actual = value / 2`
- Full brightness (255, 255, 255) results in (128, 128, 128) output
- Documented in code comments

#### Scenario: Brightness limiting
**Given** a call to `set_color(255, 255, 255)`
**When** the LED task updates the LED
**Then** the actual output is (128, 128, 128)
**And** the `LedStatus.current_color` reports the scaled values

## Cross-References

- **Depends on:** `firmware/component-detection` - registers availability in `ComponentRegistry`
- **Depends on:** `shared-types/component-status` - uses `LedStatus`, `Rgb` types
- **Related:** `firmware/button-input` - LED can flash on button press
- **Future:** BLE connection status indication (Phase 2)
- **Future:** Lock/unlock status indication (Phase 4)
