//! The lock's own pairing code: a random passcode and device number.
//!
//! The rules for a valid code come from the Matter core specification.

/// Largest valid passcode.
const MAX_PASSCODE: u32 = 99_999_998;

/// Codes that Matter forbids because they are easy to guess.
const FORBIDDEN_PASSCODES: [u32; 10] = [
    11_111_111, 22_222_222, 33_333_333, 44_444_444, 55_555_555, 66_666_666, 77_777_777, 88_888_888,
    12_345_678, 87_654_321,
];

/// The public test code. Matter allows it, but everybody knows it.
const PUBLIC_TEST_PASSCODE: u32 = 20_202_021;

/// Bits of a random or stored word that hold a passcode.
const PASSCODE_MASK: u32 = (1 << 27) - 1;

/// Bits of a random or stored word that hold a device number.
const DISCRIMINATOR_MASK: u16 = (1 << 12) - 1;

/// What a phone needs to pair with this lock.
///
/// It has no `Debug` or `Format`, so that it isn't logged by accident.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SetupCode {
    passcode: u32,
    discriminator: u16,
}

impl SetupCode {
    /// Length of the stored form.
    pub const LEN: usize = 6;

    /// Make a code from random bytes.
    ///
    /// Returns `None` if they don't give a valid code. Try again with new
    /// bytes then. Most tries succeed, and every valid code is equally likely.
    pub fn from_random(random: [u8; Self::LEN]) -> Option<Self> {
        let (passcode, discriminator) = split(random);
        Self::new(passcode & PASSCODE_MASK, discriminator & DISCRIMINATOR_MASK)
    }

    /// Read the stored form. Returns `None` if it isn't a valid code.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (passcode, discriminator) = split(bytes.try_into().ok()?);
        Self::new(passcode, discriminator)
    }

    /// The form to store.
    pub fn to_bytes(self) -> [u8; Self::LEN] {
        let [a, b, c, d] = self.passcode.to_le_bytes();
        let [e, f] = self.discriminator.to_le_bytes();
        [a, b, c, d, e, f]
    }

    /// The secret passcode.
    pub const fn passcode(self) -> u32 {
        self.passcode
    }

    /// The 12-bit number that tells this lock from other devices nearby.
    pub const fn discriminator(self) -> u16 {
        self.discriminator
    }

    fn new(passcode: u32, discriminator: u16) -> Option<Self> {
        let valid = (1..=MAX_PASSCODE).contains(&passcode)
            && !FORBIDDEN_PASSCODES.contains(&passcode)
            && passcode != PUBLIC_TEST_PASSCODE
            && discriminator <= DISCRIMINATOR_MASK;
        valid.then_some(Self {
            passcode,
            discriminator,
        })
    }
}

fn split([a, b, c, d, e, f]: [u8; SetupCode::LEN]) -> (u32, u16) {
    (u32::from_le_bytes([a, b, c, d]), u16::from_le_bytes([e, f]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn stored(passcode: u32, discriminator: u16) -> Option<SetupCode> {
        let mut bytes = [0; SetupCode::LEN];
        bytes[..4].copy_from_slice(&passcode.to_le_bytes());
        bytes[4..].copy_from_slice(&discriminator.to_le_bytes());
        SetupCode::from_bytes(&bytes)
    }

    #[test]
    fn test_guessable_and_public_codes_are_refused() {
        for passcode in FORBIDDEN_PASSCODES {
            assert!(stored(passcode, 1).is_none());
        }
        assert!(stored(PUBLIC_TEST_PASSCODE, 1).is_none());
    }

    #[test]
    fn test_codes_outside_the_allowed_range_are_refused() {
        assert!(stored(0, 1).is_none());
        assert!(stored(1, 1).is_some());
        assert!(stored(MAX_PASSCODE, 0xFFF).is_some());
        assert!(stored(MAX_PASSCODE + 1, 1).is_none());
        assert!(stored(1, 0x1000).is_none());
    }

    #[test]
    fn test_damaged_storage_is_refused() {
        assert!(SetupCode::from_bytes(&[]).is_none());
        assert!(SetupCode::from_bytes(&[1; 5]).is_none());
        assert!(SetupCode::from_bytes(&[0xFF; 6]).is_none());
    }

    proptest! {
        #[test]
        fn test_saved_code_reads_back(random: [u8; SetupCode::LEN]) {
            if let Some(code) = SetupCode::from_random(random) {
                prop_assert!(code.passcode() >= 1 && code.passcode() <= MAX_PASSCODE);
                prop_assert!(SetupCode::from_bytes(&code.to_bytes()) == Some(code));
            }
        }
    }
}
