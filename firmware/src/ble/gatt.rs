use core::cell::{Cell, RefCell};

use bleps::{
    async_attribute_server::AttributeServer,
    asynch::Ble,
    attribute_server::{NotificationData, WorkResult},
    gatt,
    no_rng::NoRng,
};
use defmt::{info, warn};
use embassy_futures::select::{Either3, select3};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embassy_time::{Duration, Instant, Timer};
use esp_radio::ble::controller::BleConnector;
use heapless::String;
use smart_lock_core::{
    ErrorCode, Response,
    ble::ConnectionMonitor,
    protocol::{Json, encode_response},
};

use crate::{
    ble::{advertising, commands::handle_command},
    components::{ComponentRegistry, button::BUTTON_LONG_PRESS_SIGNAL},
};

const LOG_CAPACITY: usize = 128;
const POLL_INTERVAL: Duration = Duration::from_millis(100);
static LOGS: Channel<CriticalSectionRawMutex, String<LOG_CAPACITY>, 8> = Channel::new();

/// Queue an already-formatted UTF-8 diagnostic line for subscribed BLE clients.
///
/// This is deliberately a parallel text sink; raw `defmt` frames are binary and are
/// never misrepresented as UTF-8. A full queue drops the newest line.
pub fn try_log_line(line: &str) -> bool {
    let mut owned = String::new();
    if owned.push_str(line).is_err() {
        return false;
    }
    LOGS.try_send(owned).is_ok()
}

fn status_json(registry: &ComponentRegistry) -> Json {
    encode_response(&Response::Status {
        components: registry.status(),
        lock_state: registry.lock_state(),
    })
    .unwrap_or_else(|_| {
        encode_response(&Response::Error {
            code: ErrorCode::InternalError,
        })
        .unwrap()
    })
}

fn read_at(value: &str, offset: usize, out: &mut [u8]) -> usize {
    if offset >= value.len() {
        return 0;
    }
    let count = out.len().min(value.len() - offset);
    out[..count].copy_from_slice(&value.as_bytes()[offset..offset + count]);
    count
}

fn now_ms() -> u64 {
    Instant::now().as_millis()
}

#[embassy_executor::task]
pub async fn ble_gatt_task(registry: &'static ComponentRegistry, connector: BleConnector<'static>) {
    // SECURITY: Commands are intentionally unauthenticated in this approved development phase.
    let mut ble = Ble::new(connector, now_ms);
    if ble.init().await.is_err() {
        warn!("BLE controller initialization failed");
        return;
    }
    let mac = esp_hal::efuse::base_mac_address();
    let name = advertising::device_name(mac.as_bytes().try_into().expect("EUI-48 MAC"));

    loop {
        if advertising::start(&mut ble, &name).await.is_err() {
            warn!("BLE advertising setup failed");
            Timer::after(Duration::from_secs(1)).await;
            continue;
        }
        info!("BLE advertising as {}", name.as_str());
        let _ = try_log_line("ble: advertising");

        let response_cache = RefCell::new(
            encode_response(&Response::Error {
                code: ErrorCode::NotPermitted,
            })
            .unwrap(),
        );
        let response_pending = Cell::new(false);
        let status_read_cache = RefCell::new(status_json(registry));
        let response_read_cache = RefCell::new(response_cache.borrow().clone());
        let monitor = RefCell::new(ConnectionMonitor::new());

        let mut read_status = |offset: usize, out: &mut [u8]| {
            monitor.borrow_mut().record_activity(now_ms());
            if offset == 0 {
                *status_read_cache.borrow_mut() = status_json(registry);
            }
            read_at(status_read_cache.borrow().as_str(), offset, out)
        };
        let mut write_command = |offset: usize, data: &[u8]| {
            monitor.borrow_mut().record_activity(now_ms());
            let response = if offset == 0 {
                handle_command(data, registry)
            } else {
                Response::Error {
                    code: ErrorCode::InvalidParameter,
                }
            };
            *response_cache.borrow_mut() = encode_response(&response).unwrap_or_else(|_| {
                encode_response(&Response::Error {
                    code: ErrorCode::InternalError,
                })
                .unwrap()
            });
            response_pending.set(true);
        };
        let mut read_response = |offset: usize, out: &mut [u8]| {
            monitor.borrow_mut().record_activity(now_ms());
            if offset == 0 {
                *response_read_cache.borrow_mut() = response_cache.borrow().clone();
            }
            read_at(response_read_cache.borrow().as_str(), offset, out)
        };
        let mut read_logs = |_offset: usize, _out: &mut [u8]| 0;

        gatt!([service {
            uuid: "12345678-1234-1234-1234-123456789abc",
            characteristics: [
                characteristic {
                    name: "status",
                    uuid: "12345678-1234-1234-1234-123456789001",
                    notify: true,
                    read: read_status
                },
                characteristic {
                    name: "command",
                    uuid: "12345678-1234-1234-1234-123456789002",
                    write: write_command
                },
                characteristic {
                    name: "response",
                    uuid: "12345678-1234-1234-1234-123456789003",
                    notify: true,
                    read: read_response
                },
                characteristic {
                    name: "logs",
                    uuid: "12345678-1234-1234-1234-123456789004",
                    notify: true,
                    read: read_logs
                },
            ],
        },]);

        let mut rng = NoRng;
        let mut server = AttributeServer::new(&mut ble, &mut gatt_attributes, &mut rng);
        // A long press while disconnected must not evict the next client.
        let _ = BUTTON_LONG_PRESS_SIGNAL.try_take();
        let mut last_revision = registry.revision();
        let mut last_notified_revision = last_revision;
        let mut last_logged_revision = last_revision;

        loop {
            match select3(
                server.do_work(),
                Timer::after(POLL_INTERVAL),
                BUTTON_LONG_PRESS_SIGNAL.wait(),
            )
            .await
            {
                Either3::First(Ok(WorkResult::GotDisconnected)) => break,
                Either3::First(Err(_)) => {
                    warn!("BLE GATT transport error");
                    break;
                }
                Either3::Third(()) => {
                    if monitor.borrow_mut().take_manual_disconnect() {
                        info!("BLE disconnect requested by long press");
                        let _ = try_log_line("ble: long-press disconnect");
                        let _ = server.disconnect(0x13).await;
                    }
                    continue;
                }
                _ => {}
            }

            monitor.borrow_mut().update(server.is_connected(), now_ms());
            if monitor.borrow_mut().take_idle_disconnect(now_ms()) {
                info!("BLE idle timeout");
                let _ = try_log_line("ble: idle timeout");
                let _ = server.disconnect(0x13).await;
                continue;
            }

            last_revision = registry.revision();
            if last_revision != last_logged_revision {
                last_logged_revision = last_revision;
                let _ = try_log_line("status: state changed");
            }
            let response_eligible = response_pending.get()
                && server.notifications_enabled(response_handle)
                && response_cache.borrow().len() <= server.notification_capacity();
            let status = status_json(registry);
            let status_eligible = last_revision != last_notified_revision
                && server.notifications_enabled(status_handle)
                && status.len() <= server.notification_capacity();
            let notification = if response_eligible {
                let cache = response_cache.borrow();
                response_pending.set(false);
                Some(NotificationData::new(response_handle, cache.as_bytes()))
            } else if status_eligible {
                last_notified_revision = last_revision;
                Some(NotificationData::new(status_handle, status.as_bytes()))
            } else if server.notifications_enabled(logs_handle)
                && server.notification_capacity() >= LOG_CAPACITY
                && let Ok(line) = LOGS.try_receive()
            {
                if line.len() <= server.notification_capacity() {
                    Some(NotificationData::new(logs_handle, line.as_bytes()))
                } else {
                    None
                }
            } else {
                None
            };

            if let Some(notification) = notification {
                monitor.borrow_mut().record_activity(now_ms());
                let _ = server.notify(notification).await;
            }
        }
        info!("BLE client disconnected; resuming advertising");
        while LOGS.try_receive().is_ok() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offset_reads_are_bounded() {
        let mut out = [0; 3];
        assert_eq!(read_at("hello", 2, &mut out), 3);
        assert_eq!(&out, b"llo");
        assert_eq!(read_at("hello", 5, &mut out), 0);
    }
}
