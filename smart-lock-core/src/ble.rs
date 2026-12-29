//! The Bluetooth service that phones use. Shared with the test tool.

/// The service, as advertised.
pub const SERVICE_UUID: u128 = 0x4db54a1d_8b4d_4962_9026_9c064f60ffd4;
/// Phones write pieces of messages here.
pub const TO_LOCK_UUID: u128 = 0xc275b3a7_4aeb_4042_8393_bf288f73925f;
/// The lock sends pieces of messages here, as notifications.
pub const FROM_LOCK_UUID: u128 = 0xee8d4c6f_1c23_4e72_a829_d77853079987;
/// Phones that can be connected at once.
pub const MAX_CONNECTIONS: usize = 3;

/// The company number that Bluetooth sets aside for tests. The advertisement
/// carries one byte under it.
pub const FLAGS_COMPANY: u16 = 0xFFFF;
/// Set in that byte while a new phone can pair.
pub const FLAG_PAIRING: u8 = 1;

/// The advertised name, from the last two bytes of the chip's address.
pub const fn device_name(mac: [u8; 6]) -> [u8; 14] {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut name = *b"SmartLock-0000";
    name[10] = HEX[(mac[4] >> 4) as usize];
    name[11] = HEX[(mac[4] & 15) as usize];
    name[12] = HEX[(mac[5] >> 4) as usize];
    name[13] = HEX[(mac[5] & 15) as usize];
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_name_ends_in_the_chip_address() {
        assert_eq!(&device_name([0, 1, 2, 3, 0x0a, 0xbc]), b"SmartLock-0ABC");
    }

    #[test]
    fn test_the_old_open_service_is_not_reused() {
        let old = 0x12345678_1234_1234_1234_123456789abc_u128;
        assert!(![SERVICE_UUID, TO_LOCK_UUID, FROM_LOCK_UUID].contains(&old));
    }
}
