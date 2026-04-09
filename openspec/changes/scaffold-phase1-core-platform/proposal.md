# Proposal: Scaffold Phase 1 Core Platform

**Change ID:** `scaffold-phase1-core-platform`
**Status:** Proposed
**Created:** 2026-01-13

## Overview

Implement Phase 1 of the smart lock project: scaffold the ESP32-C6 embedded firmware with a component detection framework and establish the smart-lock-core workspace for shared types. This phase focuses on building the foundation for modular, hardware-independent development where all peripherals are optional and independently testable.

## Motivation

The smart lock system is designed to work incrementally - starting with just the ESP32-C6 and adding optional components one at a time. Phase 1 establishes:

1. **Component Detection Framework**: A registry system that probes for optional hardware at runtime, enabling graceful degradation when components are missing
2. **Shared Type Library**: Platform-agnostic types in smart-lock-core for business logic and protocols, testable with standard Rust unit tests
3. **Async Firmware Foundation**: Embassy-based async runtime with proper initialization order for WiFi/BLE/Thread radio coexistence
4. **Manual Button Detection**: Built-in DevKit button (IO0) as the first detected component
5. **Status LED Support**: Optional WS2812B RGB LED for visual feedback during development

This phase delivers a bootable firmware that:
- Initializes all radio subsystems (WiFi, BLE, Thread via esp-radio)
- Detects and reports available hardware components
- Provides visual feedback via optional LED
- Responds to manual button presses
- Logs all activity via RTT for debugging
- Works with or without optional peripherals

## Goals

1. Establish component detection pattern that all future hardware modules will follow
2. Create shared type definitions in smart-lock-core for component status and commands
3. Implement manual button (IO0) detection and event handling
4. Implement optional WS2812B LED detection and basic status indication
5. Maintain existing radio initialization (WiFi, BLE, Thread)
6. Demonstrate modular architecture where missing hardware doesn't crash the system

## Non-Goals

- BLE GATT service implementation (deferred to Phase 2)
- WiFi HTTP API (deferred to Phase 2)
- Servo, NFC, UWB, secure element, or reed switch detection (future phases)
- Persistent configuration storage (future phases)
- Matter/Thread network formation (future phases)

## Related Capabilities

This change introduces new capabilities:

- **firmware/component-detection**: Runtime hardware detection and capability registry
- **firmware/button-input**: Manual button event handling
- **firmware/led-status**: Optional RGB LED status indication
- **shared-types/component-status**: Platform-agnostic component status types
- **shared-types/commands**: Command protocol types (preparation for Phase 2)

## Impact Assessment

**Breaking Changes:** None (new capabilities)

**Migration Required:** None

**Performance Impact:**
- ~100ms added to boot time for component probing
- Minimal runtime overhead (component registry is query-based, not polling)

**Dependencies:**
- New dependencies on `smart_leds` crate for WS2812B control
- All other dependencies already present in firmware/Cargo.toml

## Implementation Strategy

1. **Define shared types** in smart-lock-core:
   - Component status enums and structs
   - Command protocol types for future BLE/WiFi communication
   - Extend existing LockState/LockCommand as needed

2. **Create component detection framework** in firmware:
   - ComponentRegistry for tracking detected hardware
   - ComponentId enum for all possible peripherals
   - Probe pattern: timeout-based initialization with graceful failure

3. **Implement button detection**:
   - Configure IO0 as input with pull-up
   - Spawn async task to monitor button state
   - Log press/release events via defmt
   - Report button availability to registry

4. **Implement LED detection**:
   - Probe for WS2812B on IO2
   - If detected, show boot sequence (color sweep)
   - Provide simple API: set_color(RGB), show_status(ComponentStatus)
   - If missing, log status changes to console instead

5. **Update main.rs**:
   - Initialize component registry after radio setup
   - Spawn component detection tasks
   - Log detected components summary
   - Maintain existing lock state demo loop

## Testing Strategy

**Unit Tests (smart-lock-core):**
- Component status type serialization/deserialization
- Command protocol type validation
- LockState integration with component availability

**Integration Tests (firmware with Wokwi):**
- Boot sequence with all components detected
- Boot sequence with no optional components (ESP32-C6 only)
- Boot sequence with LED present, without button (verify it doesn't hang)
- Button press detection and logging
- LED color setting and status indication

**Manual Testing:**
- Flash to real ESP32-C6-DevKitC-1
- Verify RTT log output shows component detection
- Test button press on IO0
- Connect WS2812B to IO2, verify LED lights up
- Remove LED, verify graceful fallback to console logging

## Rollout Plan

1. Implement and test smart-lock-core types
2. Implement component detection framework
3. Add button detection
4. Add LED detection
5. Integration test with Wokwi simulator
6. Test on real hardware
7. Document component detection pattern for future phases

## Success Criteria

- [ ] Firmware boots successfully with or without optional components
- [ ] Component registry accurately reports button and LED availability
- [ ] Button presses are detected and logged
- [ ] LED shows boot sequence when present, silent fallback when absent
- [ ] RTT logs show clear component detection status
- [ ] All unit tests pass for smart-lock-core types
- [ ] Wokwi simulation passes with various hardware configurations
- [ ] Real hardware testing confirms detection works correctly
- [ ] Code follows clippy rules (no large stack frames, no mem::forget)

## Open Questions

None - user has confirmed scope and priorities.

## Alternatives Considered

**Alternative 1: Static Feature Flags**
- Use Cargo features to enable/disable components at compile time
- **Rejected:** Requires separate firmware builds for each hardware configuration, defeats the purpose of modular/incremental testing

**Alternative 2: Include BLE GATT in Phase 1**
- Implement full BLE service alongside component detection
- **Rejected:** User selected "Detection only" to keep Phase 1 focused on the detection framework

**Alternative 3: Detect All Peripherals**
- Probe for all hardware components (servo, NFC, UWB, etc.) in Phase 1
- **Rejected:** User prioritized button and LED first, other components added in future phases

## References

- openspec/project.md: Component detection strategy (lines 324-341)
- openspec/project.md: Phase 1 checklist (lines 440-455)
- firmware/src/bin/main.rs: Current initialization sequence
- smart-lock-core/src/lock_state.rs: Existing shared types pattern
