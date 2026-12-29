//! Button input detection and handling.
//!
//! This module handles the manual button (DevKit IO0) for user input.
//! The button uses active-low logic with internal pull-up.

use defmt::info;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};
use esp_hal::gpio::{Input, InputConfig, Pull};
use smart_lock_core::button::RESET_HOLD_MS;
use smart_lock_core::{ButtonEvent, ButtonTracker, Requester};

use super::ComponentRegistry;
use super::led::{StatusIndication, show_status_with_fallback};
use super::lock::{NobodyEnrolled, button_action, request, show_current_status};

const SAMPLE_INTERVAL: Duration = Duration::from_millis(20);

/// Fired when the button is released after a hold of 3 to 10 seconds. Opens
/// pairing for phones.
pub static BUTTON_PAIRING_SIGNAL: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// Fired once when the button has been held for 10 seconds. Forgets all phones
/// and homes.
pub static BUTTON_RESET_SIGNAL: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// Handle for an initialized button.
pub struct ButtonHandle {
    pin: Input<'static>,
}

/// Probe for a button on the given GPIO pin.
///
/// Returns `Some(ButtonHandle)` if the pin can be configured as an input,
/// or `None` if initialization fails.
pub fn probe_button(pin: impl esp_hal::gpio::InputPin + 'static) -> Option<ButtonHandle> {
    // Configure as input with internal pull-up (button connects to GND)
    let config = InputConfig::default().with_pull(Pull::Up);
    let input = Input::new(pin, config);

    // Read initial state to verify the pin works
    let initial = input.is_high();
    info!(
        "Button probe: initial state = {} (expecting HIGH when not pressed)",
        initial
    );

    Some(ButtonHandle { pin: input })
}

/// Embassy task that samples the button and acts on it.
///
/// - Short press: unlock if known to be locked, otherwise lock.
/// - Long press (3 s): on release, disconnect all phones and open pairing.
/// - Reset hold (10 s): forget all phones and paired homes.
///
/// The rules are in [`smart_lock_core::ButtonTracker`].
#[embassy_executor::task]
pub async fn button_task(registry: &'static ComponentRegistry, handle: ButtonHandle) {
    info!("Button task started");

    let mut button = ButtonTracker::new();
    loop {
        // Sampling this slowly also hides contact bounce.
        Timer::after(SAMPLE_INTERVAL).await;

        // Active low: pressed pulls the pin to ground.
        let is_down = handle.pin.is_low();
        let Some(event) = button.update(is_down, Instant::now().as_millis()) else {
            continue;
        };
        match event {
            ButtonEvent::Pressed => info!("Button pressed"),
            ButtonEvent::LongPress => {
                info!("Button long press detected!");
                show_status_with_fallback(registry, StatusIndication::Processing);
            }
            ButtonEvent::ResetHold => {
                info!("Button held for a reset");
                BUTTON_RESET_SIGNAL.signal(());
            }
            ButtonEvent::ShortPress { held_ms } => {
                info!("Button released after {}ms", held_ms);
                // A refusal is logged by the lock.
                let _ = request(
                    registry,
                    Requester::Button,
                    button_action(),
                    &NobodyEnrolled,
                );
            }
            ButtonEvent::ReleasedAfterHold { held_ms } => {
                info!("Button released after {}ms", held_ms);
                // After a reset hold the lock restarts by itself.
                if held_ms < RESET_HOLD_MS {
                    show_current_status(registry);
                    BUTTON_PAIRING_SIGNAL.signal(());
                }
            }
        }
    }
}
