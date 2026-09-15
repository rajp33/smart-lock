//! WS2812B RGB LED detection and control.
//!
//! This module handles the optional status LED for visual feedback.
//! The LED uses the RMT peripheral for precise timing of the WS2812B protocol.

use defmt::{info, warn};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::{Channel, Receiver, Sender};
use embassy_time::{Duration, Timer};
use esp_hal::gpio::Level;
use esp_hal::gpio::interconnect::PeripheralOutput;
use esp_hal::rmt::{Channel as RmtChannel, PulseCode, Rmt, Tx, TxChannelConfig, TxChannelCreator};
use smart_lock_core::{ComponentId, Rgb};

use super::ComponentRegistry;

/// Maximum LED brightness to prevent excessive current draw
const MAX_BRIGHTNESS: u8 = 128;

/// Status indications that can be shown on the LED
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusIndication {
    /// Idle state (dim white)
    Idle,
    /// Active/ready state (green)
    Active,
    /// Error state (red)
    Error,
    /// Pairing mode (blue pulse) - animation handled by task
    Pairing,
    /// Lock is locked (red)
    Locked,
    /// Lock is unlocked (green)
    Unlocked,
    /// Processing/waiting (yellow pulse)
    Processing,
}

/// Commands that can be sent to the LED task
#[derive(Debug, Clone, Copy)]
pub enum LedCommand {
    /// Set a specific RGB color
    SetColor(Rgb),
    /// Show a status indication
    ShowStatus(StatusIndication),
    /// Turn off the LED
    Off,
}

/// Channel for sending commands to the LED task
pub static LED_CHANNEL: Channel<CriticalSectionRawMutex, LedCommand, 4> = Channel::new();

/// Handle for an initialized LED.
///
/// Uses Option to handle the ownership transfer during transmit operations.
pub struct LedHandle<'d> {
    channel: Option<RmtChannel<'d, esp_hal::Blocking, Tx>>,
}

impl<'d> LedHandle<'d> {
    /// Set the LED to a specific RGB color with brightness limiting.
    pub fn set_color(&mut self, color: Rgb) {
        let r = (color.r as u16 * MAX_BRIGHTNESS as u16 / 255) as u8;
        let g = (color.g as u16 * MAX_BRIGHTNESS as u16 / 255) as u8;
        let b = (color.b as u16 * MAX_BRIGHTNESS as u16 / 255) as u8;

        self.send_ws2812_data(g, r, b);
    }

    /// Turn off the LED.
    pub fn off(&mut self) {
        self.send_ws2812_data(0, 0, 0);
    }

    /// Send raw GRB data to the WS2812B LED using RMT.
    fn send_ws2812_data(&mut self, g: u8, r: u8, b: u8) {
        // WS2812B timing (in 80MHz ticks, 12.5ns per tick):
        // T0H: 400ns = 32 ticks
        // T0L: 850ns = 68 ticks
        // T1H: 800ns = 64 ticks
        // T1L: 450ns = 36 ticks

        let t0h = 32u16;
        let t0l = 68u16;
        let t1h = 64u16;
        let t1l = 36u16;

        let mut data = [PulseCode::end_marker(); 25]; // 24 bits + 1 end marker

        let bytes = [g, r, b];
        let mut idx = 0;

        for byte in bytes {
            for bit in (0..8).rev() {
                let is_one = (byte >> bit) & 1 == 1;
                if is_one {
                    data[idx] = PulseCode::new(Level::High, t1h, Level::Low, t1l);
                } else {
                    data[idx] = PulseCode::new(Level::High, t0h, Level::Low, t0l);
                }
                idx += 1;
            }
        }
        // Last element is already end_marker

        // Take the channel, transmit, wait, and put it back
        if let Some(channel) = self.channel.take() {
            match channel.transmit(&data) {
                Ok(transaction) => {
                    // Wait for transmission to complete and get channel back
                    match transaction.wait() {
                        Ok(ch) => {
                            self.channel = Some(ch);
                        }
                        Err((e, ch)) => {
                            warn!("LED transmit wait error: {:?}", defmt::Debug2Format(&e));
                            self.channel = Some(ch);
                        }
                    }
                }
                Err(e) => {
                    // On transmit error, channel is lost
                    warn!("LED transmit error: {:?}", defmt::Debug2Format(&e));
                }
            }
        }
    }

    /// Show the boot color sequence (R→G→B→W).
    pub async fn show_boot_sequence(&mut self) {
        let colors = [Rgb::RED, Rgb::GREEN, Rgb::BLUE, Rgb::WHITE, Rgb::OFF];
        for color in colors {
            self.set_color(color);
            Timer::after(Duration::from_millis(200)).await;
        }
    }

    /// Map a status indication to an RGB color.
    fn status_to_color(status: StatusIndication) -> Rgb {
        match status {
            StatusIndication::Idle => Rgb::new(32, 32, 32), // Dim white
            StatusIndication::Active => Rgb::GREEN,
            StatusIndication::Error => Rgb::RED,
            StatusIndication::Pairing => Rgb::BLUE,
            StatusIndication::Locked => Rgb::RED,
            StatusIndication::Unlocked => Rgb::GREEN,
            StatusIndication::Processing => Rgb::new(255, 200, 0), // Yellow/amber
        }
    }

    /// Show a status indication on the LED.
    pub fn show_status(&mut self, status: StatusIndication) {
        let color = Self::status_to_color(status);
        self.set_color(color);
    }
}

/// Probe for a WS2812B LED on the given GPIO pin.
///
/// Returns `Some(LedHandle)` if the RMT peripheral can be initialized,
/// or `None` if initialization fails.
pub fn probe_led<'d, P>(rmt: Rmt<'d, esp_hal::Blocking>, pin: P) -> Option<LedHandle<'d>>
where
    P: PeripheralOutput<'d>,
{
    // Configure RMT channel for WS2812B
    let config = TxChannelConfig::default();

    match rmt.channel0.configure_tx(pin, config) {
        Ok(channel) => {
            info!("LED interface: RMT configured (physical presence not detectable)");
            Some(LedHandle {
                channel: Some(channel),
            })
        }
        Err(e) => {
            warn!("LED probe failed: {:?}", defmt::Debug2Format(&e));
            None
        }
    }
}

/// Embassy task that handles LED commands from the channel.
#[embassy_executor::task]
pub async fn led_task(registry: &'static ComponentRegistry, mut handle: LedHandle<'static>) {
    info!("LED task started, running boot sequence");

    // Show boot sequence
    handle.show_boot_sequence().await;
    registry.update_led_status(Rgb::OFF);

    // Process commands from channel
    let receiver: Receiver<'_, CriticalSectionRawMutex, LedCommand, 4> = LED_CHANNEL.receiver();

    loop {
        let cmd = receiver.receive().await;
        match cmd {
            LedCommand::SetColor(color) => {
                handle.set_color(color);
                registry.update_led_status(color);
            }
            LedCommand::ShowStatus(status) => {
                handle.show_status(status);
                registry.update_led_status(LedHandle::status_to_color(status));
            }
            LedCommand::Off => {
                handle.off();
                registry.update_led_status(Rgb::OFF);
            }
        }

        // Suppress unused warning
        let _ = registry.is_available(ComponentId::Led);
    }
}

/// Show a status indication with fallback to console logging if LED is unavailable.
pub fn show_status_with_fallback(registry: &ComponentRegistry, status: StatusIndication) {
    if registry.is_available(ComponentId::Led) {
        // Send command to LED task
        if LED_CHANNEL
            .try_send(LedCommand::ShowStatus(status))
            .is_err()
        {
            warn!("LED channel full, status not shown");
        }
    } else {
        // Fallback to console logging
        info!("Status (no LED): {:?}", defmt::Debug2Format(&status));
    }
}

/// Get a sender for the LED command channel.
pub fn led_sender() -> Sender<'static, CriticalSectionRawMutex, LedCommand, 4> {
    LED_CHANNEL.sender()
}
