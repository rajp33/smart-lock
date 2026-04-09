# Spec: Firmware - Button Input

**Capability:** `firmware/button-input`
**Change ID:** `scaffold-phase1-core-platform`

## Summary

Detection and event handling for the manual button on the ESP32-C6-DevKitC-1 development board. The button (connected to IO0) provides a physical input for manual unlock, pairing mode activation, and factory reset.

## ADDED Requirements

### Requirement: Button GPIO configuration

The firmware MUST configure IO0 as a digital input with internal pull-up for the DevKit button.

**Acceptance Criteria:**
- Uses `esp_hal::gpio::Input` with `Pull::Up` configuration
- Button pressed = logic LOW (active-low due to DevKit wiring)
- Button released = logic HIGH
- No external pull-up required

#### Scenario: Configure button GPIO
**Given** the firmware is initializing GPIO
**When** configuring IO0 for button input
**Then** it creates `Input::new(io.pins.gpio0, Pull::Up)`

---

### Requirement: Button probe detection

The button probe MUST verify GPIO is readable and register the button as available.

**Acceptance Criteria:**
- Probe performs a single GPIO read to verify pin is responsive
- Probe always succeeds on DevKit hardware (button is built-in)
- Registers `ComponentId::Button` in the registry on success
- Returns handle for button task to use

#### Scenario: Button probe on DevKit
**Given** the ESP32-C6-DevKitC-1 with built-in button
**When** button probe runs
**Then** the probe succeeds immediately
**And** `ComponentId::Button` is registered as available

---

### Requirement: Button event detection task

The firmware MUST spawn an async task that monitors button state and detects press/release events.

**Acceptance Criteria:**
- Task is an Embassy `#[embassy_executor::task]`
- Uses edge detection or polling with debounce (20ms minimum)
- Logs press events: `info!("Button pressed")`
- Logs release events: `debug!("Button released")`
- Calculates press duration for long-press detection

#### Scenario: Short button press
**Given** the button is pressed and released within 500ms
**When** the button task processes the event
**Then** it logs `info!("Button pressed")` on press
**And** logs `debug!("Button released, duration=<N>ms")` on release

#### Scenario: Long button press
**Given** the button is held for more than 3 seconds
**When** the button task detects the duration
**Then** it logs `info!("Long press detected: <N>ms")`

---

### Requirement: Button debouncing

The button input MUST be debounced to prevent spurious events from electrical noise.

**Acceptance Criteria:**
- Minimum debounce period of 20ms
- Uses software debouncing (sample after delay)
- Does not report multiple press events from single physical press
- Debounce does not significantly delay event detection (< 50ms total latency)

#### Scenario: Noisy button signal
**Given** a button press generates multiple signal transitions within 10ms
**When** the button task processes the input
**Then** only a single press event is reported

---

### Requirement: Button event channel (future integration)

The button task MUST be prepared to send events to other tasks via an Embassy channel.

**Acceptance Criteria:**
- Define `ButtonEvent` enum: `Pressed`, `Released { duration_ms: u32 }`, `LongPress`
- Task can optionally send to a channel if provided
- Channel is bounded (capacity 4 events)
- If channel is full, log warning and drop event (non-blocking)

#### Scenario: Button event consumed by main loop
**Given** a button press occurs
**When** the button task sends `ButtonEvent::Pressed` to the channel
**Then** the main loop can receive and handle the event

## Cross-References

- **Depends on:** `firmware/component-detection` - registers availability in `ComponentRegistry`
- **Related:** `firmware/led-status` - LED can indicate button press visually
- **Future:** Manual unlock command (Phase 4 when servo added)
- **Future:** Pairing mode activation (Phase 2 with BLE)
