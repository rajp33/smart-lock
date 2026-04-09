# Design: Component Detection Architecture

**Change ID:** `scaffold-phase1-core-platform`

## Overview

This document describes the architectural design for the component detection framework that enables modular hardware support in the smart lock firmware. The design prioritizes graceful degradation, compile-time type safety, and runtime flexibility.

## Architecture Diagram

```
┌─────────────────────────────────────────────────────────────────────┐
│                        smart-lock-core (no_std)                     │
│  ┌──────────────────┐  ┌──────────────────┐  ┌──────────────────┐  │
│  │  ComponentId     │  │ ComponentStatus  │  │ CommandProtocol  │  │
│  │  (enum)          │  │ (struct)         │  │ (types)          │  │
│  └──────────────────┘  └──────────────────┘  └──────────────────┘  │
└─────────────────────────────────────────────────────────────────────┘
                                  │
                    ┌─────────────┴─────────────┐
                    ▼                           ▼
┌─────────────────────────────┐   ┌─────────────────────────────────┐
│    Firmware (ESP32-C6)      │   │    Companion App (future)       │
│  ┌───────────────────────┐  │   │  ┌───────────────────────────┐  │
│  │  ComponentRegistry    │  │   │  │ DeviceState (future)      │  │
│  │  - detected: [bool;N] │  │   │  │ - deserialize status      │  │
│  │  - status()           │  │   │  │ - display capabilities    │  │
│  │  - is_available()     │  │   │  └───────────────────────────┘  │
│  └───────────────────────┘  │   └─────────────────────────────────┘
│            │                │
│  ┌─────────┴─────────┐      │
│  ▼                   ▼      │
│  ┌─────────────┐ ┌───────┐  │
│  │ ButtonTask  │ │LEDTask│  │
│  │ (async)     │ │(async)│  │
│  └─────────────┘ └───────┘  │
└─────────────────────────────┘
```

## Design Decisions

### 1. Type Definitions in smart-lock-core

**Decision:** All component-related types live in `smart-lock-core` crate.

**Rationale:**
- Single source of truth for firmware and companion app
- Unit-testable with standard `cargo test`
- Conditional `defmt::Format` derive via feature flag
- Future: serde derives for JSON serialization (BLE/HTTP protocol)

**Trade-offs:**
- (+) Type safety across crate boundaries
- (+) Easy to add serde support when needed
- (-) Requires rebuilding both crates when types change
- (-) Must be careful with `no_std` compatibility

### 2. Fixed-Size Component Registry

**Decision:** Use a fixed-size array indexed by `ComponentId` discriminant, not a heap-allocated collection.

```rust
pub struct ComponentRegistry {
    detected: [bool; ComponentId::COUNT],
}
```

**Rationale:**
- No heap allocation required for registry itself
- O(1) lookup by component ID
- Compile-time size known
- Matches embedded constraints

**Trade-offs:**
- (+) Zero heap overhead
- (+) Fast lookups
- (-) Array size must accommodate all possible components upfront
- (-) Adding new components requires recompilation

### 3. Probe-Based Detection Pattern

**Decision:** Each component implements a probe function that returns `Option<Handle>` with timeout.

```rust
async fn probe_led(pin: GpioPin<Output>) -> Option<LedHandle> {
    // Try to initialize WS2812B
    // Return None if initialization fails or times out
}
```

**Rationale:**
- Timeout prevents hangs if hardware is missing
- Option type makes absence explicit at compile time
- Async allows concurrent probing (not blocking other init)
- Handle returned only on success ensures valid use

**Trade-offs:**
- (+) Graceful failure handling
- (+) Compiler enforces checking availability
- (-) Each component needs custom probe logic
- (-) Timeout values may need tuning per component

### 4. Status Reporting Structure

**Decision:** Flat struct with optional component details, not nested enums.

```rust
pub struct ComponentStatus {
    pub button: bool,          // Simple presence flag
    pub led: Option<LedStatus>, // Optional details if present
}

pub struct LedStatus {
    pub current_color: Rgb,
}
```

**Rationale:**
- Simple serialization to JSON for BLE/HTTP
- Easy to extend with component-specific details
- Companion app can display without complex parsing

**Trade-offs:**
- (+) Simple, flat structure
- (+) Easy JSON mapping
- (-) Field duplication if many components have same status shape
- (-) Struct grows as components added

### 5. Async Tasks per Component

**Decision:** Each detectable component runs as a separate Embassy task.

```rust
#[embassy_executor::task]
async fn button_task(registry: &'static ComponentRegistry, pin: Input<'static>) {
    // Monitor button state, update registry
}
```

**Rationale:**
- Clean separation of concerns
- Tasks can be spawned conditionally (only if hardware detected)
- Embassy scheduler handles concurrency
- Easy to add/remove components

**Trade-offs:**
- (+) Modular code structure
- (+) Independent failure isolation
- (-) Task overhead per component
- (-) Shared state requires synchronization (we use `&'static`)

### 6. Command Protocol Types (Preparation)

**Decision:** Define command/response types in smart-lock-core now, implement handlers in Phase 2.

```rust
pub enum Command {
    GetStatus,
    // Future: ServoSetAngle { angle: u8 }, etc.
}

pub enum Response {
    Status(ComponentStatus),
    Error(ErrorCode),
}
```

**Rationale:**
- Types are the contract between firmware and app
- Defining early allows app development in parallel
- Firmware can stub commands before full implementation
- Ensures JSON serialization works correctly

**Trade-offs:**
- (+) Enables parallel development
- (+) Early validation of protocol design
- (-) May need to revise types as implementation progresses
- (-) Dead code until Phase 2

## Component Detection Flow

```
Boot Sequence:
─────────────────────────────────────────────────────────────

1. esp_hal::init()
   │
2. Heap allocator setup
   │
3. Embassy timer + scheduler init
   │
4. Radio init (WiFi, BLE, Thread)
   │
5. ComponentRegistry::new()        ◄── New in Phase 1
   │
6. Parallel component probing:
   │
   ├── probe_button(IO0) ──────────┬── If Ok: spawn button_task
   │                               └── If Err: log warning, continue
   │
   └── probe_led(IO2) ─────────────┬── If Ok: spawn led_task, show boot colors
                                   └── If Err: log "LED not detected", continue
   │
7. Log component summary: "Detected: [Button, LED]" or "Detected: [Button]"
   │
8. Main loop (existing lock state demo)
```

## Module Structure

### smart-lock-core/src/

```
lib.rs
├── lock_state.rs        (existing)
├── component.rs         (new: ComponentId, ComponentStatus)
└── protocol.rs          (new: Command, Response types)
```

### firmware/src/

```
lib.rs
├── bin/main.rs          (modified: add component detection)
├── components/
│   ├── mod.rs           (new: ComponentRegistry)
│   ├── button.rs        (new: button probe + task)
│   └── led.rs           (new: LED probe + task)
```

## Error Handling Strategy

| Scenario | Handling |
|----------|----------|
| Button probe timeout | Log warning, mark as unavailable, continue boot |
| LED probe timeout | Log info (expected when not connected), continue boot |
| Button task panic | Should not happen (simple GPIO read), would reset device |
| LED write failure | Log error, mark LED as failed, continue operation |
| Unknown component ID | Compile-time error (exhaustive match) |

## Future Considerations

1. **Persistent Configuration**: Store detection results in flash to speed up subsequent boots
2. **Hot-Plug Support**: Re-probe components when USB power cycled (servo detection)
3. **Component Health**: Track error counts, mark as degraded before failing
4. **Power Management**: Sleep/wake component tasks based on activity
5. **OTA Updates**: Component drivers can be updated independently

## Alternatives Considered

### Alternative: Trait-Based Component Abstraction

```rust
trait Component {
    async fn probe() -> Option<Self>;
    fn status(&self) -> ComponentStatus;
}
```

**Why rejected:**
- Adds complexity without clear benefit for Phase 1
- Trait objects require allocation or generics complexity
- Can refactor to this pattern later if needed
- YAGNI for two simple components

### Alternative: Static Feature Flags

```rust
#[cfg(feature = "led")]
mod led;
```

**Why rejected:**
- Requires separate firmware builds
- Defeats purpose of runtime detection
- Cannot test all configurations on same hardware
- User explicitly rejected this approach

### Alternative: Centralized State Machine

Single state machine managing all component states and transitions.

**Why rejected:**
- Over-engineering for Phase 1
- Components are largely independent
- Embassy tasks provide sufficient coordination
- Can introduce state machine for complex interactions later
