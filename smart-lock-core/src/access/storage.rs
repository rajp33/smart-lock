//! Saved records: encrypted, checked for damage, and replaced as a whole.
//!
//! The record format is final. Until a chip has its own burned-in key, records
//! are sealed with [`StorageKey::DEVELOPMENT`], which is public and protects
//! nothing. The lock must say so, see [`StorageKey::is_protected`].

use alloc::vec::Vec;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use rand_core::CryptoRngCore;

/// Version of the record format.
const VERSION: u8 = 1;
/// Length of the random number that starts every encryption.
const NONCE_LEN: usize = 12;
/// Version, protection, nonce and tag.
const OVERHEAD: usize = 2 + NONCE_LEN + 16;

/// Why a record could not be read or written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum StoreError {
    /// The flash did not work.
    Unavailable,
    /// The record is damaged, or was sealed with another key.
    Damaged,
}

/// Flash with numbered slots.
///
/// [`write`](Self::write) must replace a record as a whole: after a power loss,
/// the slot holds either the complete old record or the complete new one.
pub trait RecordStore {
    /// Read a slot. `None` if it is empty.
    fn read(&mut self, slot: u8) -> Result<Option<Vec<u8>>, StoreError>;
    /// Replace a slot.
    fn write(&mut self, slot: u8, record: &[u8]) -> Result<(), StoreError>;
    /// Empty a slot.
    fn erase(&mut self, slot: u8) -> Result<(), StoreError>;
}

/// The key that seals all records.
#[derive(Clone, zeroize::Zeroize, zeroize::ZeroizeOnDrop)]
pub struct StorageKey {
    bytes: [u8; 32],
    protected: bool,
}

impl StorageKey {
    /// A fixed, public key for locks without a burned-in one. Protects nothing.
    pub const DEVELOPMENT: Self = Self {
        bytes: *b"smart-lock development key, open",
        protected: false,
    };

    /// A key that only this chip can make.
    pub const fn from_chip(bytes: [u8; 32]) -> Self {
        Self {
            bytes,
            protected: true,
        }
    }

    /// Whether stored keys are safe from someone who reads the flash.
    pub const fn is_protected(&self) -> bool {
        self.protected
    }

    /// Bound into every record, so records can't be moved between slots.
    const fn context(&self, slot: u8) -> [u8; 3] {
        [VERSION, self.protected as u8, slot]
    }

    /// Seal a record for a slot.
    pub fn seal(
        &self,
        slot: u8,
        plain: &[u8],
        rng: &mut impl CryptoRngCore,
    ) -> Result<Vec<u8>, StoreError> {
        let mut nonce = [0; NONCE_LEN];
        rng.fill_bytes(&mut nonce);
        let context = self.context(slot);
        let sealed = Aes256Gcm::new(&self.bytes.into())
            .encrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: plain,
                    aad: &context,
                },
            )
            .map_err(|_| StoreError::Unavailable)?;
        let mut record = Vec::with_capacity(plain.len() + OVERHEAD);
        record.extend_from_slice(&context[..2]);
        record.extend_from_slice(&nonce);
        record.extend_from_slice(&sealed);
        Ok(record)
    }

    /// Open a record from a slot.
    pub fn open(&self, slot: u8, record: &[u8]) -> Result<Vec<u8>, StoreError> {
        let context = self.context(slot);
        if record.len() < OVERHEAD || record[..2] != context[..2] {
            return Err(StoreError::Damaged);
        }
        let (nonce, sealed) = record[2..].split_at(NONCE_LEN);
        Aes256Gcm::new(&self.bytes.into())
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: sealed,
                    aad: &context,
                },
            )
            .map_err(|_| StoreError::Damaged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::testing::TestRng;
    use proptest::prelude::*;

    #[test]
    fn test_record_opens_only_in_its_slot_and_with_its_key() {
        let key = StorageKey::from_chip([1; 32]);
        let record = key.seal(3, b"secret", &mut TestRng::default()).unwrap();
        assert_eq!(key.open(3, &record).unwrap(), b"secret");
        assert_eq!(key.open(4, &record), Err(StoreError::Damaged));
        let other = StorageKey::from_chip([2; 32]);
        assert_eq!(other.open(3, &record), Err(StoreError::Damaged));
        assert_eq!(
            StorageKey::DEVELOPMENT.open(3, &record),
            Err(StoreError::Damaged)
        );
    }

    #[test]
    fn test_development_key_reports_no_protection() {
        assert!(!StorageKey::DEVELOPMENT.is_protected());
        assert!(StorageKey::from_chip([1; 32]).is_protected());
    }

    #[test]
    fn test_same_record_never_looks_the_same_twice() {
        let mut rng = TestRng::default();
        let key = StorageKey::DEVELOPMENT;
        assert_ne!(key.seal(1, b"x", &mut rng), key.seal(1, b"x", &mut rng));
    }

    proptest! {
        #[test]
        fn test_any_damage_is_noticed(position in 0usize..38, bit in 0u8..8) {
            let key = StorageKey::from_chip([1; 32]);
            let mut record = key.seal(3, b"12345678", &mut TestRng::default()).unwrap();
            prop_assert_eq!(record.len(), 38);
            record[position] ^= 1 << bit;
            prop_assert_eq!(key.open(3, &record), Err(StoreError::Damaged));
            prop_assert_eq!(key.open(3, &record[..position]), Err(StoreError::Damaged));
        }
    }
}
