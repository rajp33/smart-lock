# Companion App Design

## Overview

A cross-platform companion app built with Tauri for configuring, commissioning, and managing the smart lock. The app adapts its interface based on detected hardware capabilities, matching the lock's modular architecture.

---

## App Purpose

### Primary Functions
1. **Initial commissioning**: Pair lock with Matter ecosystem (Apple Home, Google Home, etc.)
2. **Hardware detection & configuration**: Identify connected peripherals and configure them
3. **Servo calibration**: Interactive tool to find lock/unlock positions
4. **Development/debugging**: View component status, logs, and diagnostics
5. **Credential management**: Provision NFC credentials (Home Keys)
6. **Firmware updates**: OTA (Over-The-Air) updates via BLE or WiFi

### Non-Goals
- **Daily lock/unlock**: Use native smart home apps (Apple Home, Google Home)
- **Cloud services**: Lock operates locally via Matter/Thread
- **Account system**: No user accounts needed (Matter handles this)

---

## Why Tauri?

### Perfect Match for This Project

| Feature | Benefit |
|---------|---------|
| **Rust backend** | Share code/types with lock firmware |
| **Web frontend** | Rapid UI development with any framework (React, Vue, Svelte) |
| **Cross-platform** | Desktop (macOS/Windows/Linux) + Mobile (iOS/Android via Tauri Mobile) |
| **Small bundle size** | ~3MB vs 50MB+ for Electron |
| **Native APIs** | Access to BLE, networking, filesystem |
| **Security** | Sandboxed WebView with controlled backend access |
| **No runtime** | Compiles to native binary (no JS runtime to ship) |

### Architecture Benefits

```
┌─────────────────────────────────────────────────────────┐
│                 Tauri App Frontend                      │
│            (React/Svelte/Vue + TypeScript)              │
│                                                         │
│  - Component status dashboard                          │
│  - Servo calibration UI                                │
│  - Real-time logs display                              │
│  - Configuration forms                                 │
└────────────┬────────────────────────────────────────────┘
             │ IPC (commands/events)
             ▼
┌─────────────────────────────────────────────────────────┐
│                Tauri Rust Backend                       │
│                                                         │
│  - BLE communication (btleplug)                        │
│  - WiFi HTTP client (reqwest)                          │
│  - Shared types with lock firmware                     │
│  - Command protocol implementation                     │
│  - Log streaming and parsing                           │
└────────────┬────────────────────────────────────────────┘
             │ BLE / WiFi / USB Serial
             ▼
┌─────────────────────────────────────────────────────────┐
│              ESP32-C6 Smart Lock                        │
└─────────────────────────────────────────────────────────┘
```

---

## Tech Stack

### Frontend
- **Framework**: Svelte (or React/Vue - developer preference)
- **Styling**: Tailwind CSS
- **State Management**: Svelte stores (or Zustand for React)
- **Charts/Visualization**: Chart.js or D3.js for diagnostics
- **UI Components**: shadcn/ui (or custom components)

### Backend (Tauri Core)
- **Language**: Rust
- **BLE**: `btleplug` crate (cross-platform BLE)
- **HTTP Client**: `reqwest` (for WiFi communication)
- **Serialization**: `serde` + `serde_json` (shared with lock firmware)
- **Async Runtime**: `tokio` (same as Embassy patterns)
- **Serial**: `serialport` crate (for USB debugging)

### Shared Types
```rust
// Can be shared between app and firmware via workspace
// openspec/types/src/lib.rs

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentStatus {
    pub servo: Option<ServoStatus>,
    pub uwb: Option<UwbStatus>,
    pub nfc: Option<NfcStatus>,
    pub secure_element: Option<SecureElementStatus>,
    pub led: Option<LedStatus>,
    pub reed_switch: Option<ReedSwitchStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LockCommand {
    GetStatus,
    ServoSetAngle { angle: u8 },
    ServoSavePositions { locked: u8, unlocked: u8 },
    LockTest,
    ComponentEnable { component: String, enabled: bool },
    WifiConfig { ssid: String, password: String },
    FactoryReset,
}
```

---

## Communication Architecture

### Multi-Protocol Approach

```
┌─────────────────────────────────────────────────────────────┐
│                     Tauri Companion App                      │
│              (Desktop: macOS/Windows/Linux)                  │
│              (Mobile: iOS/Android via Tauri Mobile)          │
└────┬──────────────────┬──────────────────┬──────────────────┘
     │                  │                  │
     │ BLE              │ WiFi (local)     │ USB Serial (dev)
     │ (commissioning   │ (configuration   │ (debugging)
     │  & debug)        │  & OTA)          │
     │                  │                  │
     ▼                  ▼                  ▼
┌─────────────────────────────────────────────────────────────┐
│                     ESP32-C6 Smart Lock                      │
│  - BLE advertising (before commissioning)                    │
│  - WiFi soft-AP or STA mode (configuration server)          │
│  - USB CDC (RTT logs)                                       │
└─────────────────────────────────────────────────────────────┘
```

### Protocol Selection Strategy

| Phase | Protocol | Purpose | Implementation |
|-------|----------|---------|----------------|
| **Discovery** | BLE | Find nearby locks | `btleplug` scan |
| **Calibration** | BLE or WiFi | Real-time servo control | Low latency needed |
| **Configuration** | WiFi preferred | Update settings | HTTP REST API |
| **OTA Updates** | WiFi | Firmware updates | Chunked upload |
| **Development** | USB Serial | Direct RTT logs | `serialport` crate |
| **Diagnostics** | BLE | Remote debugging | Works without network |

---

## Project Structure

```
smart-lock/
├── firmware/              # ESP32-C6 firmware (existing)
│   ├── src/
│   └── Cargo.toml
│
├── companion-app/         # Tauri app (new)
│   ├── src-tauri/         # Rust backend
│   │   ├── src/
│   │   │   ├── main.rs
│   │   │   ├── ble/       # BLE communication module
│   │   │   │   ├── mod.rs
│   │   │   │   ├── scanner.rs
│   │   │   │   └── connection.rs
│   │   │   ├── wifi/      # WiFi HTTP client
│   │   │   │   └── mod.rs
│   │   │   ├── serial/    # USB serial debugging
│   │   │   │   └── mod.rs
│   │   │   └── commands.rs # Tauri command handlers
│   │   ├── Cargo.toml
│   │   └── tauri.conf.json
│   │
│   ├── src/               # Frontend (Svelte/React/Vue)
│   │   ├── App.svelte
│   │   ├── lib/
│   │   │   ├── components/
│   │   │   │   ├── DeviceList.svelte
│   │   │   │   ├── ComponentStatus.svelte
│   │   │   │   ├── ServoCalibration.svelte
│   │   │   │   ├── Diagnostics.svelte
│   │   │   │   └── LiveLogs.svelte
│   │   │   ├── stores/
│   │   │   │   ├── device.ts
│   │   │   │   └── logs.ts
│   │   │   └── types.ts   # TypeScript types (generated from Rust)
│   │   └── main.ts
│   │
│   ├── package.json
│   └── vite.config.ts
│
└── shared-types/          # Shared Rust types (new workspace member)
    ├── src/
    │   ├── lib.rs
    │   ├── commands.rs
    │   └── status.rs
    └── Cargo.toml
```

---

## Tauri Backend Implementation

### Main Tauri Setup

```rust
// companion-app/src-tauri/src/main.rs

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ble;
mod wifi;
mod serial;
mod commands;

use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            // Initialize BLE adapter
            let ble_adapter = ble::init_adapter()?;
            app.manage(ble_adapter);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::scan_devices,
            commands::connect_device,
            commands::disconnect_device,
            commands::send_command,
            commands::start_log_stream,
            commands::calibrate_servo,
            commands::update_firmware,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
```

### BLE Communication Module

```rust
// companion-app/src-tauri/src/ble/mod.rs

use btleplug::api::{Central, Manager as _, Peripheral, ScanFilter, WriteType};
use btleplug::platform::{Adapter, Manager};
use serde::{Deserialize, Serialize};
use shared_types::LockCommand;
use std::sync::Arc;
use tauri::State;
use tokio::sync::Mutex;
use uuid::Uuid;

// UUIDs for our custom GATT service
const SMARTLOCK_SERVICE_UUID: Uuid =
    uuid::uuid!("12345678-1234-1234-1234-123456789abc");
const CHAR_COMMAND_UUID: Uuid =
    uuid::uuid!("12345678-1234-1234-1234-123456789ab2");
const CHAR_RESPONSE_UUID: Uuid =
    uuid::uuid!("12345678-1234-1234-1234-123456789ab3");
const CHAR_LOGS_UUID: Uuid =
    uuid::uuid!("12345678-1234-1234-1234-123456789ab4");

#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredDevice {
    pub id: String,
    pub name: Option<String>,
    pub rssi: Option<i16>,
}

pub async fn scan_for_locks(
    adapter: &Adapter,
    duration_secs: u64,
) -> Result<Vec<DiscoveredDevice>, String> {
    adapter
        .start_scan(ScanFilter::default())
        .await
        .map_err(|e| e.to_string())?;

    tokio::time::sleep(tokio::time::Duration::from_secs(duration_secs)).await;

    let peripherals = adapter.peripherals().await.map_err(|e| e.to_string())?;

    let mut devices = Vec::new();
    for peripheral in peripherals {
        let properties = peripheral.properties().await.map_err(|e| e.to_string())?;

        if let Some(props) = properties {
            // Filter for our smart lock devices
            if let Some(name) = &props.local_name {
                if name.starts_with("SmartLock") {
                    devices.push(DiscoveredDevice {
                        id: peripheral.id().to_string(),
                        name: props.local_name,
                        rssi: props.rssi,
                    });
                }
            }
        }
    }

    Ok(devices)
}

pub async fn send_command_to_lock(
    adapter: &Adapter,
    device_id: &str,
    command: LockCommand,
) -> Result<serde_json::Value, String> {
    // Find peripheral by ID
    let peripherals = adapter.peripherals().await.map_err(|e| e.to_string())?;
    let peripheral = peripherals
        .into_iter()
        .find(|p| p.id().to_string() == device_id)
        .ok_or("Device not found")?;

    // Connect if not already connected
    if !peripheral.is_connected().await.map_err(|e| e.to_string())? {
        peripheral.connect().await.map_err(|e| e.to_string())?;
    }

    // Discover services
    peripheral.discover_services().await.map_err(|e| e.to_string())?;

    // Find our custom characteristic
    let chars = peripheral.characteristics();
    let cmd_char = chars
        .iter()
        .find(|c| c.uuid == CHAR_COMMAND_UUID)
        .ok_or("Command characteristic not found")?;

    // Serialize and send command
    let cmd_json = serde_json::to_vec(&command).map_err(|e| e.to_string())?;
    peripheral
        .write(cmd_char, &cmd_json, WriteType::WithResponse)
        .await
        .map_err(|e| e.to_string())?;

    // Read response
    let resp_char = chars
        .iter()
        .find(|c| c.uuid == CHAR_RESPONSE_UUID)
        .ok_or("Response characteristic not found")?;

    let response_data = peripheral
        .read(resp_char)
        .await
        .map_err(|e| e.to_string())?;

    let response: serde_json::Value =
        serde_json::from_slice(&response_data).map_err(|e| e.to_string())?;

    Ok(response)
}
```

### Tauri Commands (Frontend API)

```rust
// companion-app/src-tauri/src/commands.rs

use crate::ble;
use shared_types::LockCommand;
use tauri::State;
use std::sync::Arc;
use tokio::sync::Mutex;

type BleAdapter = Arc<Mutex<btleplug::platform::Adapter>>;

#[tauri::command]
pub async fn scan_devices(
    adapter: State<'_, BleAdapter>,
) -> Result<Vec<ble::DiscoveredDevice>, String> {
    let adapter = adapter.lock().await;
    ble::scan_for_locks(&adapter, 5).await
}

#[tauri::command]
pub async fn connect_device(
    adapter: State<'_, BleAdapter>,
    device_id: String,
) -> Result<(), String> {
    // Connection logic
    Ok(())
}

#[tauri::command]
pub async fn send_command(
    adapter: State<'_, BleAdapter>,
    device_id: String,
    command: LockCommand,
) -> Result<serde_json::Value, String> {
    let adapter = adapter.lock().await;
    ble::send_command_to_lock(&adapter, &device_id, command).await
}

#[tauri::command]
pub async fn calibrate_servo(
    adapter: State<'_, BleAdapter>,
    device_id: String,
    angle: u8,
) -> Result<(), String> {
    let adapter = adapter.lock().await;
    let cmd = LockCommand::ServoSetAngle { angle };
    ble::send_command_to_lock(&adapter, &device_id, cmd).await?;
    Ok(())
}

#[tauri::command]
pub async fn start_log_stream(
    app_handle: tauri::AppHandle,
    adapter: State<'_, BleAdapter>,
    device_id: String,
) -> Result<(), String> {
    // Spawn task to stream logs and emit events to frontend
    let adapter = adapter.lock().await.clone();

    tauri::async_runtime::spawn(async move {
        // Subscribe to log characteristic notifications
        // Emit events to frontend: app_handle.emit_all("log", log_line)
    });

    Ok(())
}
```

---

## Frontend Implementation (Svelte Example)

### Main App Component

```svelte
<!-- companion-app/src/App.svelte -->

<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/tauri';
  import { listen } from '@tauri-apps/api/event';

  import DeviceList from './lib/components/DeviceList.svelte';
  import ComponentStatus from './lib/components/ComponentStatus.svelte';
  import ServoCalibration from './lib/components/ServoCalibration.svelte';
  import Diagnostics from './lib/components/Diagnostics.svelte';

  let currentView = 'devices'; // 'devices' | 'status' | 'calibration' | 'diagnostics'
  let connectedDevice = null;

  onMount(() => {
    // Listen for log events from backend
    listen('log', (event) => {
      console.log('Lock log:', event.payload);
    });
  });
</script>

<main class="container mx-auto p-6">
  <header class="mb-8">
    <h1 class="text-3xl font-bold">Smart Lock Companion</h1>
    {#if connectedDevice}
      <p class="text-gray-600">Connected to: {connectedDevice.name}</p>
    {/if}
  </header>

  <nav class="flex gap-4 mb-6">
    <button
      class:active={currentView === 'devices'}
      on:click={() => currentView = 'devices'}>
      Devices
    </button>
    <button
      class:active={currentView === 'status'}
      disabled={!connectedDevice}
      on:click={() => currentView = 'status'}>
      Status
    </button>
    <button
      class:active={currentView === 'calibration'}
      disabled={!connectedDevice}
      on:click={() => currentView = 'calibration'}>
      Calibration
    </button>
    <button
      class:active={currentView === 'diagnostics'}
      disabled={!connectedDevice}
      on:click={() => currentView = 'diagnostics'}>
      Diagnostics
    </button>
  </nav>

  <div class="content">
    {#if currentView === 'devices'}
      <DeviceList bind:connectedDevice />
    {:else if currentView === 'status'}
      <ComponentStatus deviceId={connectedDevice?.id} />
    {:else if currentView === 'calibration'}
      <ServoCalibration deviceId={connectedDevice?.id} />
    {:else if currentView === 'diagnostics'}
      <Diagnostics deviceId={connectedDevice?.id} />
    {/if}
  </div>
</main>

<style>
  button.active {
    @apply bg-blue-500 text-white;
  }
</style>
```

### Servo Calibration Component

```svelte
<!-- companion-app/src/lib/components/ServoCalibration.svelte -->

<script lang="ts">
  import { invoke } from '@tauri-apps/api/tauri';

  export let deviceId: string;

  let currentAngle = 90;
  let lockedPosition: number | null = null;
  let unlockedPosition: number | null = null;
  let isMoving = false;

  async function setServoAngle(angle: number) {
    isMoving = true;
    try {
      await invoke('calibrate_servo', { deviceId, angle });
      currentAngle = angle;
    } catch (e) {
      console.error('Failed to set servo angle:', e);
    } finally {
      isMoving = false;
    }
  }

  function saveLockedPosition() {
    lockedPosition = currentAngle;
  }

  function saveUnlockedPosition() {
    unlockedPosition = currentAngle;
  }

  async function saveCalibration() {
    if (lockedPosition === null || unlockedPosition === null) {
      alert('Please set both locked and unlocked positions');
      return;
    }

    try {
      await invoke('send_command', {
        deviceId,
        command: {
          ServoSavePositions: {
            locked: lockedPosition,
            unlocked: unlockedPosition
          }
        }
      });
      alert('Calibration saved!');
    } catch (e) {
      console.error('Failed to save calibration:', e);
    }
  }
</script>

<div class="calibration-panel">
  <h2 class="text-2xl font-bold mb-4">Servo Calibration</h2>

  <div class="mb-6">
    <label class="block mb-2">Current Angle: {currentAngle}°</label>
    <input
      type="range"
      min="0"
      max="180"
      bind:value={currentAngle}
      on:change={() => setServoAngle(currentAngle)}
      disabled={isMoving}
      class="w-full" />
  </div>

  <div class="instructions mb-6 p-4 bg-gray-100 rounded">
    <h3 class="font-semibold mb-2">Instructions:</h3>
    <ol class="list-decimal ml-4">
      <li>Move slider until lock is in LOCKED position</li>
      <li>Click "Save as Locked Position"</li>
      <li>Move slider until lock is in UNLOCKED position</li>
      <li>Click "Save as Unlocked Position"</li>
      <li>Click "Save Calibration" to persist settings</li>
    </ol>
  </div>

  <div class="positions mb-6">
    <p>Locked Position: {lockedPosition ?? '--'}°</p>
    <p>Unlocked Position: {unlockedPosition ?? '--'}°</p>
  </div>

  <div class="actions flex gap-4">
    <button
      class="btn btn-primary"
      on:click={saveLockedPosition}>
      Save as Locked Position
    </button>
    <button
      class="btn btn-primary"
      on:click={saveUnlockedPosition}>
      Save as Unlocked Position
    </button>
    <button
      class="btn btn-success"
      on:click={saveCalibration}
      disabled={lockedPosition === null || unlockedPosition === null}>
      Save Calibration
    </button>
  </div>
</div>
```

### Component Status Dashboard

```svelte
<!-- companion-app/src/lib/components/ComponentStatus.svelte -->

<script lang="ts">
  import { invoke } from '@tauri-apps/api/tauri';
  import { onMount } from 'svelte';

  export let deviceId: string;

  let status = null;
  let loading = true;

  async function fetchStatus() {
    loading = true;
    try {
      const response = await invoke('send_command', {
        deviceId,
        command: 'GetStatus'
      });
      status = response;
    } catch (e) {
      console.error('Failed to fetch status:', e);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    fetchStatus();
    // Refresh every 5 seconds
    const interval = setInterval(fetchStatus, 5000);
    return () => clearInterval(interval);
  });
</script>

<div class="status-panel">
  <h2 class="text-2xl font-bold mb-4">Hardware Status</h2>

  {#if loading}
    <p>Loading...</p>
  {:else if status}
    <div class="grid grid-cols-2 gap-4">
      <div class="component-card" class:available={status.components.servo}>
        <h3>Servo Motor</h3>
        <p class="status">{status.components.servo ? '✓ Detected' : '✗ Not detected'}</p>
        {#if status.components.servo}
          <p class="detail">Angle: {status.components.servo.angle}°</p>
        {/if}
      </div>

      <div class="component-card" class:available={status.components.uwb}>
        <h3>UWB Module</h3>
        <p class="status">{status.components.uwb ? '✓ Detected' : '✗ Not detected'}</p>
      </div>

      <div class="component-card" class:available={status.components.nfc}>
        <h3>NFC Reader</h3>
        <p class="status">{status.components.nfc ? '✓ Detected' : '✗ Not detected'}</p>
      </div>

      <div class="component-card" class:available={status.components.secure_element}>
        <h3>Secure Element</h3>
        <p class="status">{status.components.secure_element ? '✓ Detected' : '✗ Not detected'}</p>
      </div>

      <div class="component-card" class:available={status.components.led}>
        <h3>Status LED</h3>
        <p class="status">{status.components.led ? '✓ Detected' : '✗ Not detected'}</p>
      </div>

      <div class="component-card" class:available={status.components.reed_switch}>
        <h3>Reed Switch</h3>
        <p class="status">{status.components.reed_switch ? '✓ Detected' : '✗ Not detected'}</p>
      </div>
    </div>

    <div class="system-info mt-6">
      <h3 class="font-semibold mb-2">System Information</h3>
      <p>Firmware: v{status.system.firmware_version}</p>
      <p>Uptime: {Math.floor(status.system.uptime_secs / 3600)}h {Math.floor((status.system.uptime_secs % 3600) / 60)}m</p>
      <p>Heap Free: {(status.system.heap_free / 1024).toFixed(1)} KB</p>
    </div>
  {/if}
</div>

<style>
  .component-card {
    @apply p-4 border rounded bg-gray-50;
  }

  .component-card.available {
    @apply border-green-500 bg-green-50;
  }
</style>
```

---

## Development Workflow

### Workspace Setup

```toml
# smart-lock/Cargo.toml (workspace root)

[workspace]
members = [
    "firmware",
    "companion-app/src-tauri",
    "shared-types"
]

[workspace.dependencies]
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
defmt = "1.0.1"
```

### Shared Types Package

```rust
// shared-types/src/lib.rs

#![cfg_attr(not(feature = "std"), no_std)]

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct ComponentStatus {
    pub servo: Option<ServoStatus>,
    pub uwb: Option<UwbStatus>,
    pub nfc: Option<NfcStatus>,
    pub secure_element: Option<SecureElementStatus>,
    pub led: Option<LedStatus>,
    pub reed_switch: Option<ReedSwitchStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct ServoStatus {
    pub available: bool,
    pub enabled: bool,
    pub angle: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum LockCommand {
    GetStatus,
    ServoSetAngle { angle: u8 },
    ServoSavePositions { locked: u8, unlocked: u8 },
    LockTest,
    ComponentEnable { component: String, enabled: bool },
    WifiConfig { ssid: String, password: String },
    FactoryReset,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct CommandResponse {
    pub result: CommandResult,
    pub message: Option<String>,
    pub data: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum CommandResult {
    Ok,
    Error,
}
```

### Type Generation for Frontend

```bash
# Use specta + tauri-specta to generate TypeScript types from Rust

# companion-app/src-tauri/Cargo.toml
[dependencies]
tauri = { version = "1.5", features = ["api-all"] }
specta = "1.0"
tauri-specta = "1.0"
```

```rust
// Auto-generate TypeScript types
#[tauri::command]
#[specta::specta]
pub async fn send_command(
    adapter: State<'_, BleAdapter>,
    device_id: String,
    command: LockCommand,
) -> Result<CommandResponse, String> {
    // ...
}
```

---

## Development Roadmap

### Phase 1: Basic App Structure (Week 1)
- [ ] Set up Tauri project
- [ ] Create shared-types workspace member
- [ ] Implement BLE scanning (btleplug)
- [ ] Basic device list UI

### Phase 2: BLE Communication (Week 1-2)
- [ ] Implement BLE GATT client
- [ ] Send/receive commands
- [ ] Component status display
- [ ] Error handling

### Phase 3: Servo Calibration UI (Week 2)
- [ ] Interactive slider component
- [ ] Real-time angle feedback
- [ ] Save positions to lock
- [ ] Test lock cycle

### Phase 4: Diagnostics & Logs (Week 2-3)
- [ ] Live log streaming via BLE
- [ ] Component test suite
- [ ] System metrics display
- [ ] Export diagnostics

### Phase 5: WiFi Configuration (Week 3)
- [ ] HTTP client for WiFi API
- [ ] WiFi credentials form
- [ ] Network status display
- [ ] OTA firmware upload

### Phase 6: Matter Integration (Week 4)
- [ ] QR code display for commissioning
- [ ] Platform-specific Matter APIs
- [ ] Commission verification
- [ ] Post-commission control

### Phase 7: Mobile Support (Week 5+)
- [ ] Tauri Mobile setup (iOS/Android)
- [ ] Mobile-optimized UI
- [ ] Platform-specific permissions
- [ ] App store preparation

---

## Platform-Specific Considerations

### Desktop (macOS/Windows/Linux)
- ✓ Full BLE support via btleplug
- ✓ USB serial for development
- ✓ Larger screen for detailed diagnostics
- Best for initial development

### Mobile (iOS/Android via Tauri Mobile)
- BLE support (platform-specific)
- Matter commissioning APIs
- Smaller screen requires responsive UI
- Better for on-the-go configuration

### Permissions Required

**macOS/iOS:**
- Bluetooth (NSBluetoothAlwaysUsageDescription)
- Network (for WiFi communication)
- HomeKit (for Matter commissioning)

**Windows:**
- Bluetooth
- Network

**Linux:**
- Bluetooth (via BlueZ)
- Network

**Android:**
- BLUETOOTH, BLUETOOTH_ADMIN
- ACCESS_FINE_LOCATION (required for BLE scanning)
- INTERNET

---

## Why Tauri > Flutter for This Project

| Aspect | Tauri | Flutter |
|--------|-------|---------|
| **Code Sharing** | Full Rust type sharing with firmware | Requires FFI or code generation |
| **Bundle Size** | ~3-5 MB | ~20-50 MB |
| **Native Integration** | Direct Rust crates (btleplug, etc.) | Platform channels required |
| **Development Speed** | Leverage existing Rust knowledge | Learn new language (Dart) |
| **Desktop Support** | First-class | Third-party/experimental |
| **Ecosystem** | Rust crates | Flutter packages |
| **Type Safety** | End-to-end Rust types | Requires manual sync |

---

## Recommendation

Start with **Tauri desktop app** for:
1. Faster development (leverage Rust knowledge)
2. Better debugging tools
3. Easier BLE integration
4. Code sharing with firmware

Add **Tauri Mobile** later when:
- Desktop app is stable
- Mobile-specific features needed
- Ready for app store deployment

The modular architecture allows building the app incrementally, just like the firmware!
