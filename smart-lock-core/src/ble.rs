//! Stable BLE UUIDs and bounded transport constants shared with clients.

pub const SERVICE_UUID: &str = "12345678-1234-1234-1234-123456789abc";
pub const STATUS_CHAR_UUID: &str = "12345678-1234-1234-1234-123456789001";
pub const COMMAND_CHAR_UUID: &str = "12345678-1234-1234-1234-123456789002";
pub const RESPONSE_CHAR_UUID: &str = "12345678-1234-1234-1234-123456789003";
pub const LOGS_CHAR_UUID: &str = "12345678-1234-1234-1234-123456789004";
pub const MAX_CONNECTIONS: usize = 1;
pub const IDLE_TIMEOUT_SECS: u64 = 5 * 60;

/// Tracks one client connection and decides when firmware should end it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct ConnectionMonitor {
    last_activity_ms: Option<u64>,
    disconnect_requested: bool,
}

impl ConnectionMonitor {
    /// Create a monitor with no connected client.
    pub const fn new() -> Self {
        Self {
            last_activity_ms: None,
            disconnect_requested: false,
        }
    }

    /// Record the current link state, starting the idle timer on connection.
    pub fn update(&mut self, connected: bool, now_ms: u64) {
        if !connected {
            *self = Self::new();
        } else if self.last_activity_ms.is_none() {
            self.last_activity_ms = Some(now_ms);
        }
    }

    /// Restart the idle timer after a read, write, or notification.
    pub fn record_activity(&mut self, now_ms: u64) {
        self.last_activity_ms = Some(now_ms);
    }

    /// Return `true` once when the connected client has been idle too long.
    pub fn take_idle_disconnect(&mut self, now_ms: u64) -> bool {
        let idle = self
            .last_activity_ms
            .is_some_and(|last| now_ms.saturating_sub(last) >= IDLE_TIMEOUT_SECS * 1000);
        idle && self.take_manual_disconnect()
    }

    /// Return `true` once per connection when a local override may end it.
    pub fn take_manual_disconnect(&mut self) -> bool {
        let accepted = self.last_activity_ms.is_some() && !self.disconnect_requested;
        self.disconnect_requested |= accepted;
        accepted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMEOUT_MS: u64 = IDLE_TIMEOUT_SECS * 1000;

    #[test]
    fn test_idle_time_does_not_accumulate_without_a_client() {
        let mut monitor = ConnectionMonitor::new();
        monitor.update(false, 0);
        assert!(!monitor.take_idle_disconnect(TIMEOUT_MS * 2));
        monitor.update(true, TIMEOUT_MS * 2);
        assert!(!monitor.take_idle_disconnect(TIMEOUT_MS * 2 + 1));
    }

    #[test]
    fn test_idle_disconnect_is_requested_once_at_timeout() {
        let mut monitor = ConnectionMonitor::new();
        monitor.update(true, 1000);
        assert!(!monitor.take_idle_disconnect(1000 + TIMEOUT_MS - 1));
        assert!(monitor.take_idle_disconnect(1000 + TIMEOUT_MS));
        assert!(!monitor.take_idle_disconnect(1000 + TIMEOUT_MS + 1));
    }

    #[test]
    fn test_activity_restarts_idle_time() {
        let mut monitor = ConnectionMonitor::new();
        monitor.update(true, 0);
        monitor.record_activity(TIMEOUT_MS - 1);
        monitor.update(true, TIMEOUT_MS);
        assert!(!monitor.take_idle_disconnect(TIMEOUT_MS));
        assert!(monitor.take_idle_disconnect(TIMEOUT_MS * 2 - 1));
    }

    #[test]
    fn test_manual_disconnect_requires_a_client_and_fires_once() {
        let mut monitor = ConnectionMonitor::new();
        assert!(!monitor.take_manual_disconnect());
        monitor.update(true, 0);
        assert!(monitor.take_manual_disconnect());
        assert!(!monitor.take_manual_disconnect());
        assert!(!monitor.take_idle_disconnect(TIMEOUT_MS));
    }

    #[test]
    fn test_reconnect_starts_a_fresh_connection() {
        let mut monitor = ConnectionMonitor::new();
        monitor.update(true, 0);
        assert!(monitor.take_idle_disconnect(TIMEOUT_MS));
        monitor.update(false, TIMEOUT_MS + 1);
        monitor.update(true, TIMEOUT_MS + 2);
        assert!(!monitor.take_idle_disconnect(TIMEOUT_MS + 3));
        assert!(monitor.take_idle_disconnect(TIMEOUT_MS * 2 + 2));
    }
}
