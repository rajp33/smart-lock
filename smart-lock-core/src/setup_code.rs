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

/// Where the lock keeps its setup code.
pub trait SetupCodeStore {
    /// Why the storage can't be used.
    type Error;

    /// The saved bytes, or `None` if nothing was ever saved.
    fn load(&mut self) -> Result<Option<&[u8]>, Self::Error>;

    /// Save the code.
    fn save(&mut self, bytes: &[u8; SetupCode::LEN]) -> Result<(), Self::Error>;
}

/// Where the code from [`load_or_create`] came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum SetupCodeOrigin {
    /// It was saved before.
    Saved,
    /// This is the lock's first start, so it was made now.
    New,
    /// The saved one was damaged. The code on the lock's label no longer works.
    ReplacedDamaged,
}

/// Read the saved setup code, or make and save one on the first start.
///
/// An error stops here. A code made after a failed read wouldn't match the
/// lock's label, and one that can't be saved would be gone after a restart.
pub fn load_or_create<S: SetupCodeStore>(
    store: &mut S,
    mut random: impl FnMut() -> [u8; SetupCode::LEN],
) -> Result<(SetupCode, SetupCodeOrigin), S::Error> {
    let origin = match store.load()?.map(SetupCode::from_bytes) {
        Some(Some(code)) => return Ok((code, SetupCodeOrigin::Saved)),
        Some(None) => SetupCodeOrigin::ReplacedDamaged,
        None => SetupCodeOrigin::New,
    };
    let code = loop {
        if let Some(code) = SetupCode::from_random(random()) {
            break code;
        }
    };
    store.save(&code.to_bytes())?;
    Ok((code, origin))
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
        assert!(SetupCode::from_bytes(&[1; 6]).is_some());
        assert!(SetupCode::from_bytes(&[1; 7]).is_none());
        assert!(SetupCode::from_bytes(&[0xFF; 6]).is_none());
    }

    #[test]
    fn test_random_bits_outside_the_code_are_dropped() {
        // Passcode 12 345 679 and device number 0xABC, with every spare bit set.
        let passcode = (12_345_679 | !PASSCODE_MASK).to_le_bytes();
        let discriminator = (0xABC | !DISCRIMINATOR_MASK).to_le_bytes();
        let [a, b, c, d] = passcode;
        let [e, f] = discriminator;
        let code = SetupCode::from_random([a, b, c, d, e, f]).expect("a valid code");
        assert_eq!(code.passcode(), 12_345_679);
        assert_eq!(code.discriminator(), 0xABC);
    }

    const CODE: [u8; SetupCode::LEN] = [1; SetupCode::LEN];
    const INVALID: [u8; SetupCode::LEN] = [0; SetupCode::LEN];

    #[derive(Default)]
    struct Store {
        saved: Option<Vec<u8>>,
        load_fails: bool,
        save_fails: bool,
        saves: usize,
    }

    impl SetupCodeStore for Store {
        type Error = &'static str;

        fn load(&mut self) -> Result<Option<&[u8]>, Self::Error> {
            if self.load_fails {
                return Err("load");
            }
            Ok(self.saved.as_deref())
        }

        fn save(&mut self, bytes: &[u8; SetupCode::LEN]) -> Result<(), Self::Error> {
            if self.save_fails {
                return Err("save");
            }
            self.saves += 1;
            self.saved = Some(bytes.to_vec());
            Ok(())
        }
    }

    fn no_random() -> [u8; SetupCode::LEN] {
        panic!("no new code may be made")
    }

    #[test]
    fn test_saved_code_is_used_again() {
        let mut store = Store {
            saved: Some(CODE.to_vec()),
            ..Store::default()
        };
        let result = load_or_create(&mut store, no_random);
        assert!(result.is_ok_and(|(code, origin)| {
            code.to_bytes() == CODE && origin == SetupCodeOrigin::Saved
        }));
        assert_eq!(store.saves, 0);
    }

    #[test]
    fn test_first_start_saves_the_first_valid_code() {
        let mut store = Store::default();
        let mut tries = [INVALID, CODE].into_iter();
        let result = load_or_create(&mut store, || tries.next().expect("two tries"));
        assert!(result.is_ok_and(|(code, origin)| {
            code.to_bytes() == CODE && origin == SetupCodeOrigin::New
        }));
        assert_eq!(store.saved.as_deref(), Some(&CODE[..]));
        assert_eq!(store.saves, 1);
    }

    #[test]
    fn test_damaged_code_is_replaced() {
        let mut store = Store {
            saved: Some(INVALID.to_vec()),
            ..Store::default()
        };
        let result = load_or_create(&mut store, || CODE);
        assert!(result.is_ok_and(|(_, origin)| origin == SetupCodeOrigin::ReplacedDamaged));
        assert_eq!(store.saved.as_deref(), Some(&CODE[..]));
    }

    #[test]
    fn test_unreadable_storage_makes_no_new_code() {
        let mut store = Store {
            load_fails: true,
            ..Store::default()
        };
        assert_eq!(load_or_create(&mut store, no_random).err(), Some("load"));
        assert_eq!(store.saves, 0);
    }

    #[test]
    fn test_code_that_cannot_be_saved_is_not_used() {
        let mut store = Store {
            save_fails: true,
            ..Store::default()
        };
        assert_eq!(load_or_create(&mut store, || CODE).err(), Some("save"));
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
