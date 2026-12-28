//! Phones, random numbers and flash for the tests.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use ml_dsa::signature::Keypair as _;
use ml_dsa::{MlDsa65, Seed, SigningKey as MlDsaSigningKey};
use p256::ecdsa::SigningKey as P256SigningKey;
use p256::ecdsa::signature::Signer;
use rand_chacha::ChaCha20Rng;
use rand_core::{RngCore, SeedableRng};

use super::crypto::{LockKeys, PhoneKeys, Secret};
use super::handshake::{NewPhone, Platform};
use super::phones::Access;
use super::storage::{RecordStore, StorageKey, StoreError};
use crate::permission::PhoneId;

/// Repeatable random numbers, different for every instance.
#[derive(Clone)]
pub struct TestRng(ChaCha20Rng);

impl Default for TestRng {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(ChaCha20Rng::seed_from_u64(
            NEXT.fetch_add(1, Ordering::Relaxed),
        ))
    }
}

impl RngCore for TestRng {
    fn next_u32(&mut self) -> u32 {
        self.0.next_u32()
    }
    fn next_u64(&mut self) -> u64 {
        self.0.next_u64()
    }
    fn fill_bytes(&mut self, bytes: &mut [u8]) {
        self.0.fill_bytes(bytes);
    }
    fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), rand_core::Error> {
        self.0.try_fill_bytes(bytes)
    }
}

impl rand_core::CryptoRng for TestRng {}

/// A phone with keys made from a number.
pub struct TestPhone {
    ml_dsa: MlDsaSigningKey<MlDsa65>,
    p256: P256SigningKey,
    secret: Secret,
}

impl TestPhone {
    pub fn new(number: u8) -> Self {
        Self {
            ml_dsa: MlDsaSigningKey::from_seed(&Seed::from([number; 32])),
            p256: P256SigningKey::from_slice(&[number; 32]).unwrap(),
            secret: Secret::from([number; 32]),
        }
    }

    pub fn keys(&self) -> PhoneKeys {
        let ml_dsa = self.ml_dsa.verifying_key().encode();
        let p256 = self.p256.verifying_key().to_encoded_point(true);
        PhoneKeys::from_bytes(&[&ml_dsa[..], p256.as_bytes()].concat()).unwrap()
    }

    pub fn id(&self) -> PhoneId {
        self.keys().id()
    }

    pub fn secret(&self) -> Secret {
        self.secret.clone()
    }

    /// Use the secret that the lock handed out.
    pub fn set_secret(&mut self, secret: Secret) {
        self.secret = secret;
    }

    pub fn new_phone(&self, name: &str) -> NewPhone {
        NewPhone {
            keys: self.keys(),
            name: name.into(),
            platform: Platform::Mac,
        }
    }

    pub fn sign(&self, text: &[u8]) -> Vec<u8> {
        let ml_dsa = self
            .ml_dsa
            .expanded_key()
            .sign_deterministic(text, b"")
            .unwrap()
            .encode();
        let p256: p256::ecdsa::Signature = self.p256.sign(text);
        [&ml_dsa[..], &p256.to_bytes()].concat()
    }
}

/// Flash that keeps its records when the lock restarts, and can fail.
#[derive(Clone, Default)]
pub struct TestStore(Rc<RefCell<TestFlash>>);

#[derive(Default)]
struct TestFlash {
    records: BTreeMap<u8, Vec<u8>>,
    writes_left: Option<usize>,
}

impl TestStore {
    /// Lose power after this many more writes.
    pub fn lose_power_after(&self, writes: usize) {
        self.0.borrow_mut().writes_left = Some(writes);
    }

    pub fn restore_power(&self) {
        self.0.borrow_mut().writes_left = None;
    }

    /// Flip a bit in a saved record.
    pub fn damage(&self, slot: u8) {
        *self
            .0
            .borrow_mut()
            .records
            .get_mut(&slot)
            .unwrap()
            .last_mut()
            .unwrap() ^= 1;
    }

    pub fn swap(&self, a: u8, b: u8) {
        let records = &mut self.0.borrow_mut().records;
        let (old_a, old_b) = (records.remove(&a).unwrap(), records.remove(&b).unwrap());
        records.insert(a, old_b);
        records.insert(b, old_a);
    }

    pub fn raw(&self) -> Vec<Vec<u8>> {
        self.0.borrow().records.values().cloned().collect()
    }
}

impl TestFlash {
    fn spend_write(&mut self) -> Result<(), StoreError> {
        match &mut self.writes_left {
            Some(0) => Err(StoreError::Unavailable),
            Some(left) => {
                *left -= 1;
                Ok(())
            }
            None => Ok(()),
        }
    }
}

impl RecordStore for TestStore {
    fn read(&mut self, slot: u8) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.0.borrow().records.get(&slot).cloned())
    }

    fn write(&mut self, slot: u8, record: &[u8]) -> Result<(), StoreError> {
        let mut flash = self.0.borrow_mut();
        flash.spend_write()?;
        flash.records.insert(slot, record.to_vec());
        Ok(())
    }

    fn erase(&mut self, slot: u8) -> Result<(), StoreError> {
        let mut flash = self.0.borrow_mut();
        flash.spend_write()?;
        flash.records.remove(&slot);
        Ok(())
    }
}

/// Load a lock, with new keys if it is empty.
pub fn load(
    mut store: TestStore,
    storage_key: StorageKey,
    rng: &mut TestRng,
) -> Result<Access<TestStore>, StoreError> {
    let new_keys = Access::needs_keys(&mut store)?.then(|| LockKeys::generate(rng).unwrap());
    Access::load(store, storage_key, new_keys, rng)
}
