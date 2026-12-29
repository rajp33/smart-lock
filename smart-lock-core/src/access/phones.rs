//! The enrolled phones, their roles, and how new ones join.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use rand_core::CryptoRngCore;
use zeroize::Zeroizing;

use super::crypto::{
    LOCK_SAVED_LEN, LockKeys, PHONE_PUBLIC_LEN, PairingCode, PairingKind, PhoneKeys, Secret,
};
use super::handshake::{Entry, NewPhone, Platform, Secrets, is_valid_name};
use super::passkey::Passkey;
use super::storage::{RecordStore, StorageKey, StoreError};
use crate::permission::{Enrollment, PhoneId, Requester};

/// How many phones can be enrolled.
pub const MAX_PHONES: usize = 16;
/// How long pairing with the setup code stays open after the button was held.
pub const WINDOW_MS: u64 = 60_000;
/// How long an invite can be used.
pub const INVITE_MS: u64 = 10 * 60_000;

/// Slot of the lock's own record. Phones follow it.
const LOCK_SLOT: u8 = 0;

/// What a phone may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[serde(rename_all = "lowercase")]
#[repr(u8)]
pub enum Role {
    /// Lock, unlock and see the status.
    Member = 0,
    /// Also manage phones and settings, and read logs.
    Owner = 1,
}

impl Role {
    const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Role::Member),
            1 => Some(Role::Owner),
            _ => None,
        }
    }
}

/// Why a change was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Refusal {
    /// The pairing window is closed, or the code is no longer valid.
    NotOpen,
    /// All places are taken.
    Full,
    /// That would leave the lock without an owner.
    LastOwner,
    /// There is no such phone.
    NotFound,
    /// The name can't be used.
    BadName,
    /// It could not be saved.
    Storage,
}

impl From<StoreError> for Refusal {
    fn from(_: StoreError) -> Self {
        Refusal::Storage
    }
}

/// An enrolled phone, without its public keys, which stay in flash.
#[derive(Debug, Clone, PartialEq)]
pub struct Phone {
    /// The phone's id.
    pub id: PhoneId,
    /// What it may do.
    pub role: Role,
    /// Its name.
    pub name: String,
    /// What kind of device it is.
    pub platform: Platform,
    /// Set if it needs Touch ID or Face ID.
    pub passkey: Option<Passkey>,
    secret: Secret,
    /// One bit for the place of each owner who hasn't been told about it.
    untold: u16,
}

struct Invite {
    code: Secret,
    role: Role,
    until_ms: u64,
}

/// Everything the lock knows about who may use it.
pub struct Access<S> {
    store: S,
    storage_key: StorageKey,
    keys: Arc<LockKeys>,
    setup_code: Secret,
    /// Phones saved under another number have been erased.
    epoch: u32,
    phones: [Option<Phone>; MAX_PHONES],
    window_until_ms: Option<u64>,
    invite: Option<Invite>,
}

impl<S: RecordStore> Access<S> {
    /// Whether the lock is empty, so that [`load`](Self::load) needs new keys.
    pub fn needs_keys(store: &mut S) -> Result<bool, StoreError> {
        Ok(store.read(LOCK_SLOT)?.is_none())
    }

    /// Load everything. An empty lock gets `new_keys` and a new setup code.
    ///
    /// `rng` must be truly random, which on the chip needs a radio to be on.
    ///
    /// If the lock's own record is damaged this fails, and Bluetooth must stay
    /// off. A damaged phone record only locks out that phone.
    pub fn load(
        mut store: S,
        storage_key: StorageKey,
        new_keys: Option<LockKeys>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Self, StoreError> {
        let (keys, setup_code, epoch) = match store.read(LOCK_SLOT)? {
            Some(record) => {
                let saved = Zeroizing::new(storage_key.open(LOCK_SLOT, &record)?);
                decode_lock(&saved).ok_or(StoreError::Damaged)?
            }
            None => {
                let keys = new_keys.ok_or(StoreError::Unavailable)?;
                // Random, so phones left over from an earlier lock record stay out.
                (keys, Secret::random(rng), rng.next_u32())
            }
        };
        let mut access = Self {
            store,
            storage_key,
            keys: Arc::new(keys),
            setup_code,
            epoch,
            phones: [const { None }; MAX_PHONES],
            window_until_ms: None,
            invite: None,
        };
        if access.store.read(LOCK_SLOT)?.is_none() {
            let code = access.setup_code.clone();
            access.save_lock(&code, epoch, rng)?;
        }
        for place in 0..MAX_PHONES {
            access.phones[place] = access.load_phone(place).map(|(phone, _)| phone);
        }
        Ok(access)
    }

    /// The lock's keys, for the calculation thread.
    pub fn keys(&self) -> Arc<LockKeys> {
        self.keys.clone()
    }

    /// Whether stored keys are safe from someone who reads the flash.
    pub fn is_protected(&self) -> bool {
        self.storage_key.is_protected()
    }

    /// The setup code to print and hide on the lock.
    pub fn setup_code(&self) -> PairingCode {
        PairingCode {
            kind: PairingKind::SetupCode,
            fingerprint: self.keys.public().fingerprint(),
            code: self.setup_code.clone(),
        }
    }

    /// All enrolled phones.
    pub fn phones(&self) -> impl Iterator<Item = &Phone> {
        self.phones.iter().flatten()
    }

    /// Look up an enrolled phone.
    pub fn phone(&self, id: PhoneId) -> Option<&Phone> {
        self.phones().find(|phone| phone.id == id)
    }

    /// Read a phone's public keys from flash.
    pub fn phone_keys(&mut self, id: PhoneId) -> Option<PhoneKeys> {
        let place = self.place(id)?;
        let (_, keys) = self.load_phone(place)?;
        (keys.id() == id).then_some(keys)
    }

    /// The button was held for 3 seconds: allow the setup code for a minute.
    ///
    /// Disconnect all clients when calling this.
    pub fn open_window(&mut self, now_ms: u64) {
        self.window_until_ms = Some(now_ms + WINDOW_MS);
    }

    /// Whether the setup code works now.
    pub fn window_open(&self, now_ms: u64) -> bool {
        self.window_until_ms.is_some_and(|until| now_ms < until)
    }

    /// Whether a new phone can pair now, one way or the other. Only then may
    /// the lock's public keys be read.
    pub fn pairing_open(&self, now_ms: u64) -> bool {
        self.window_open(now_ms) || self.live_invite(now_ms).is_some()
    }

    fn live_invite(&self, now_ms: u64) -> Option<&Invite> {
        self.invite.as_ref().filter(|i| now_ms < i.until_ms)
    }

    /// The secrets that can answer a hello now. `None` if there are none.
    pub fn secrets(&self, entry: Entry, now_ms: u64) -> Option<Secrets> {
        match entry {
            Entry::Enrolled => Some(Secrets::Phones(
                self.phones()
                    .map(|phone| (phone.id, phone.secret.clone()))
                    .collect(),
            )),
            Entry::Pairing(kind) => self
                .code(kind, now_ms)
                .map(|(code, _)| Secrets::Pairing(kind, code.clone())),
        }
    }

    /// The code that works now for a kind of pairing, and the role it gives.
    fn code(&self, kind: PairingKind, now_ms: u64) -> Option<(&Secret, Role)> {
        match kind {
            PairingKind::SetupCode => self
                .window_open(now_ms)
                .then_some((&self.setup_code, Role::Owner)),
            PairingKind::Invite => self.live_invite(now_ms).map(|i| (&i.code, i.role)),
        }
    }

    /// Enroll a phone that has proved itself with `used`.
    ///
    /// The code must still be valid. Returns the phone's new secret and role.
    /// A phone that was enrolled before keeps its place.
    pub fn enroll(
        &mut self,
        kind: PairingKind,
        used: &Secret,
        new: NewPhone,
        now_ms: u64,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(Secret, Role), Refusal> {
        let role = match self.code(kind, now_ms) {
            Some((code, role)) if code == used => role,
            Some(_) | None => return Err(Refusal::NotOpen),
        };
        let id = new.keys.id();
        let place = match self.place(id) {
            Some(place) => {
                if role == Role::Member && self.is_last_owner(place) {
                    return Err(Refusal::LastOwner);
                }
                place
            }
            None => self
                .phones
                .iter()
                .position(Option::is_none)
                .ok_or(Refusal::Full)?,
        };
        let untold = match kind {
            PairingKind::SetupCode => self.owners() & !(1 << place),
            PairingKind::Invite => 0,
        };
        let phone = Phone {
            id,
            role,
            name: new.name,
            platform: new.platform,
            passkey: None,
            secret: Secret::random(rng),
            untold,
        };
        self.save_phone(place, &phone, &new.keys, rng)?;
        let secret = phone.secret.clone();
        self.phones[place] = Some(phone);
        match kind {
            PairingKind::SetupCode => self.window_until_ms = None,
            PairingKind::Invite => self.invite = None,
        }
        Ok((secret, role))
    }

    /// Make an invite for one phone. It replaces an earlier one.
    pub fn invite(
        &mut self,
        role: Role,
        now_ms: u64,
        rng: &mut impl CryptoRngCore,
    ) -> Result<PairingCode, Refusal> {
        if self.phones.iter().all(Option::is_some) {
            return Err(Refusal::Full);
        }
        let code = Secret::random(rng);
        self.invite = Some(Invite {
            code: code.clone(),
            role,
            until_ms: now_ms + INVITE_MS,
        });
        Ok(PairingCode {
            kind: PairingKind::Invite,
            fingerprint: self.keys.public().fingerprint(),
            code,
        })
    }

    /// Change a phone's name.
    pub fn rename(
        &mut self,
        id: PhoneId,
        name: &str,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), Refusal> {
        if !is_valid_name(name) {
            return Err(Refusal::BadName);
        }
        self.change(id, |phone| phone.name = name.into(), rng)
    }

    /// Turn Touch ID or Face ID on for a phone, or off with `None`.
    pub fn set_passkey(
        &mut self,
        id: PhoneId,
        passkey: Option<Passkey>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), Refusal> {
        self.change(id, |phone| phone.passkey = passkey, rng)
    }

    /// Remove a phone. Its open sessions end at their next step.
    pub fn remove(&mut self, id: PhoneId) -> Result<(), Refusal> {
        let place = self.place(id).ok_or(Refusal::NotFound)?;
        if self.is_last_owner(place) {
            return Err(Refusal::LastOwner);
        }
        self.store.erase(slot(place))?;
        self.phones[place] = None;
        Ok(())
    }

    /// Replace the setup code. Enrolled phones keep working.
    pub fn replace_setup_code(
        &mut self,
        rng: &mut impl CryptoRngCore,
    ) -> Result<PairingCode, Refusal> {
        let code = Secret::random(rng);
        self.save_lock(&code, self.epoch, rng)?;
        self.setup_code = code;
        self.window_until_ms = None;
        Ok(self.setup_code())
    }

    /// The button was held for 10 seconds: forget all phones and invites.
    ///
    /// The lock's keys and setup code stay. One write forgets all phones, so a
    /// power loss can't leave some of them behind.
    pub fn forget_phones(&mut self, rng: &mut impl CryptoRngCore) -> Result<(), StoreError> {
        let epoch = self.epoch.wrapping_add(1);
        let code = self.setup_code.clone();
        self.save_lock(&code, epoch, rng)?;
        self.epoch = epoch;
        self.phones = [const { None }; MAX_PHONES];
        self.invite = None;
        self.window_until_ms = None;
        for place in 0..MAX_PHONES {
            // Only cleaning up: these records no longer count.
            let _ = self.store.erase(slot(place));
        }
        Ok(())
    }

    /// Phones added with the setup code that this owner hasn't been told about.
    pub fn news_for(&self, owner: PhoneId) -> Vec<&Phone> {
        let bit = match self.place(owner) {
            Some(place) => 1u16 << place,
            None => return Vec::new(),
        };
        self.phones().filter(|p| p.untold & bit != 0).collect()
    }

    /// Remember that this owner has seen the [news](Self::news_for).
    pub fn told(&mut self, owner: PhoneId, rng: &mut impl CryptoRngCore) -> Result<(), Refusal> {
        let place = self.place(owner).ok_or(Refusal::NotFound)?;
        let news: Vec<PhoneId> = self.news_for(owner).iter().map(|p| p.id).collect();
        for id in news {
            self.change(id, |phone| phone.untold &= !(1 << place), rng)?;
        }
        Ok(())
    }

    fn place(&self, id: PhoneId) -> Option<usize> {
        self.phones
            .iter()
            .position(|phone| phone.as_ref().is_some_and(|phone| phone.id == id))
    }

    /// One bit for each place that has an owner.
    fn owners(&self) -> u16 {
        self.phones
            .iter()
            .enumerate()
            .filter(|(_, phone)| phone.as_ref().is_some_and(|p| p.role == Role::Owner))
            .fold(0, |bits, (place, _)| bits | 1 << place)
    }

    fn is_last_owner(&self, place: usize) -> bool {
        self.owners() == 1 << place
    }

    fn change(
        &mut self,
        id: PhoneId,
        change: impl FnOnce(&mut Phone),
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), Refusal> {
        let place = self.place(id).ok_or(Refusal::NotFound)?;
        let (mut phone, keys) = self.load_phone(place).ok_or(Refusal::Storage)?;
        change(&mut phone);
        self.save_phone(place, &phone, &keys, rng)?;
        self.phones[place] = Some(phone);
        Ok(())
    }

    fn save_lock(
        &mut self,
        code: &Secret,
        epoch: u32,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), StoreError> {
        let mut saved = Zeroizing::new(Vec::with_capacity(LOCK_SAVED_LEN + 36));
        saved.extend_from_slice(&epoch.to_le_bytes());
        saved.extend_from_slice(code.as_bytes());
        saved.extend_from_slice(&Zeroizing::new(self.keys.to_saved()));
        let record = self.storage_key.seal(LOCK_SLOT, &saved, rng)?;
        self.store.write(LOCK_SLOT, &record)
    }

    fn save_phone(
        &mut self,
        place: usize,
        phone: &Phone,
        keys: &PhoneKeys,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), StoreError> {
        let mut saved = Zeroizing::new(Vec::with_capacity(PHONE_PUBLIC_LEN + 256));
        saved.extend_from_slice(&self.epoch.to_le_bytes());
        saved.extend_from_slice(&[phone.role as u8, phone.platform as u8]);
        saved.extend_from_slice(&phone.untold.to_le_bytes());
        saved.extend_from_slice(phone.secret.as_bytes());
        saved.extend_from_slice(keys.as_bytes());
        saved.push(phone.name.len() as u8);
        saved.extend_from_slice(phone.name.as_bytes());
        if let Some(passkey) = &phone.passkey {
            saved.extend_from_slice(&passkey.key);
            saved.extend_from_slice(&passkey.site);
            saved.extend_from_slice(passkey.origin.as_bytes());
        }
        let record = self.storage_key.seal(slot(place), &saved, rng)?;
        self.store.write(slot(place), &record)
    }

    fn load_phone(&mut self, place: usize) -> Option<(Phone, PhoneKeys)> {
        let record = self.store.read(slot(place)).ok()??;
        let saved = Zeroizing::new(self.storage_key.open(slot(place), &record).ok()?);
        decode_phone(&saved, self.epoch)
    }
}

impl<S: RecordStore> Enrollment for Access<S> {
    /// Only knows about phones. The firmware asks Matter about homes.
    fn is_enrolled(&self, requester: Requester) -> bool {
        match requester {
            Requester::Phone(id) => self.phone(id).is_some(),
            Requester::Button | Requester::MatterHome { .. } | Requester::MatterPairing => false,
        }
    }
}

const fn slot(place: usize) -> u8 {
    LOCK_SLOT + 1 + place as u8
}

fn take<const N: usize>(rest: &mut &[u8]) -> Option<[u8; N]> {
    let (taken, left) = rest.split_first_chunk::<N>()?;
    *rest = left;
    Some(*taken)
}

fn decode_lock(mut saved: &[u8]) -> Option<(LockKeys, Secret, u32)> {
    let epoch = u32::from_le_bytes(take(&mut saved)?);
    let code = Secret::from(take::<32>(&mut saved)?);
    Some((LockKeys::from_saved(saved)?, code, epoch))
}

fn decode_phone(mut saved: &[u8], epoch: u32) -> Option<(Phone, PhoneKeys)> {
    let rest = &mut saved;
    if u32::from_le_bytes(take(rest)?) != epoch {
        return None;
    }
    let [role, platform] = take(rest)?;
    let untold = u16::from_le_bytes(take(rest)?);
    let secret = Secret::from(take::<32>(rest)?);
    let (keys, after) = rest.split_at_checked(PHONE_PUBLIC_LEN)?;
    let keys = PhoneKeys::from_bytes(keys)?;
    *rest = after;
    let [name_len] = take(rest)?;
    let (name, after) = rest.split_at_checked(usize::from(name_len))?;
    *rest = after;
    let passkey = if rest.is_empty() {
        None
    } else {
        Some(Passkey {
            key: take(rest)?,
            site: take(rest)?,
            origin: String::from(core::str::from_utf8(rest).ok()?),
        })
    };
    let phone = Phone {
        id: keys.id(),
        role: Role::from_byte(role)?,
        name: String::from(core::str::from_utf8(name).ok()?),
        platform: Platform::from_byte(platform),
        passkey,
        secret,
        untold,
    };
    Some((phone, keys))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::passkey::tests as passkeys;
    use crate::access::testing::{self, TestPhone, TestRng, TestStore};

    fn load(store: &TestStore) -> Access<TestStore> {
        testing::load(
            store.clone(),
            StorageKey::DEVELOPMENT,
            &mut TestRng::default(),
        )
        .unwrap()
    }

    /// Add a phone with the setup code.
    fn add_owner(access: &mut Access<TestStore>, number: u8, now_ms: u64) -> PhoneId {
        access.open_window(now_ms);
        let code = access.setup_code.clone();
        let phone = TestPhone::new(number).new_phone("Owner");
        let id = phone.keys.id();
        let (_, role) = access
            .enroll(
                PairingKind::SetupCode,
                &code,
                phone,
                now_ms,
                &mut TestRng::default(),
            )
            .unwrap();
        assert_eq!(role, Role::Owner);
        id
    }

    fn add_by_invite(
        access: &mut Access<TestStore>,
        number: u8,
        role: Role,
    ) -> Result<PhoneId, Refusal> {
        let rng = &mut TestRng::default();
        let invite = access.invite(role, 0, rng)?;
        let phone = TestPhone::new(number).new_phone("Guest");
        let id = phone.keys.id();
        access.enroll(PairingKind::Invite, &invite.code, phone, 0, rng)?;
        Ok(id)
    }

    #[test]
    fn test_phones_and_keys_survive_a_restart() {
        let store = TestStore::default();
        let mut access = load(&store);
        let owner = add_owner(&mut access, 1, 0);
        let member = add_by_invite(&mut access, 2, Role::Member).unwrap();
        let passkey = Passkey::new(&passkeys::public_key(), passkeys::SITE, passkeys::ORIGIN);
        let rng = &mut TestRng::default();
        access.set_passkey(owner, passkey, rng).unwrap();
        access.rename(member, "Kitchen", rng).unwrap();

        let mut again = load(&store);
        assert_eq!(again.setup_code(), access.setup_code());
        assert_eq!(again.phones, access.phones);
        assert_eq!(again.phone(member).unwrap().name, "Kitchen");
        assert_eq!(again.phone_keys(owner), Some(TestPhone::new(1).keys()));
        assert!(!again.pairing_open(0));
    }

    #[test]
    fn test_setup_code_needs_the_window() {
        let mut access = load(&TestStore::default());
        let entry = Entry::Pairing(PairingKind::SetupCode);
        assert!(access.secrets(entry, 0).is_none());
        access.open_window(1_000);
        assert!(access.secrets(entry, 60_999).is_some());
        assert!(access.secrets(entry, 61_000).is_none());

        // Too late is too late, even if the hello came in time.
        let code = access.setup_code.clone();
        let phone = TestPhone::new(1).new_phone("Late");
        let rng = &mut TestRng::default();
        assert_eq!(
            access.enroll(PairingKind::SetupCode, &code, phone, 61_000, rng),
            Err(Refusal::NotOpen)
        );
    }

    #[test]
    fn test_window_closes_after_one_phone_and_stays_open_after_a_wrong_code() {
        let mut access = load(&TestStore::default());
        access.open_window(0);
        let phone = TestPhone::new(1).new_phone("Wrong");
        let rng = &mut TestRng::default();
        let wrong = Secret::from([1; 32]);
        assert_eq!(
            access.enroll(PairingKind::SetupCode, &wrong, phone, 0, rng),
            Err(Refusal::NotOpen)
        );
        assert!(access.window_open(59_999));
        add_owner(&mut access, 1, 0);
        assert!(!access.window_open(0));
    }

    #[test]
    fn test_open_window_does_not_make_an_invite_valid() {
        let mut access = load(&TestStore::default());
        access.open_window(0);
        assert!(
            access
                .secrets(Entry::Pairing(PairingKind::Invite), 0)
                .is_none()
        );
    }

    #[test]
    fn test_invite_works_once_for_ten_minutes_and_not_after_a_restart() {
        let store = TestStore::default();
        let mut access = load(&store);
        add_owner(&mut access, 1, 0);
        let rng = &mut TestRng::default();
        let invite = access.invite(Role::Member, 0, rng).unwrap();
        let entry = Entry::Pairing(PairingKind::Invite);
        assert!(access.pairing_open(INVITE_MS - 1));
        assert!(!access.pairing_open(INVITE_MS));
        assert!(load(&store).secrets(entry, 0).is_none());

        let mut enroll = |access: &mut Access<TestStore>, number| {
            let phone = TestPhone::new(number).new_phone("Guest");
            access.enroll(PairingKind::Invite, &invite.code, phone, 5, rng)
        };
        assert_eq!(enroll(&mut access, 2).unwrap().1, Role::Member);
        assert_eq!(enroll(&mut access, 3), Err(Refusal::NotOpen));
        assert!(!access.pairing_open(5));
    }

    #[test]
    fn test_other_owners_hear_about_setup_code_phones_once() {
        let store = TestStore::default();
        let mut access = load(&store);
        let first = add_owner(&mut access, 1, 0);
        let member = add_by_invite(&mut access, 2, Role::Member).unwrap();
        assert!(access.news_for(first).is_empty());

        let second = add_owner(&mut access, 3, 0);
        assert!(access.news_for(second).is_empty());
        assert!(access.news_for(member).is_empty());
        let mut access = load(&store);
        let news: Vec<_> = access.news_for(first).iter().map(|p| p.id).collect();
        assert_eq!(news, [second]);
        access.told(first, &mut TestRng::default()).unwrap();
        assert!(load(&store).news_for(first).is_empty());
    }

    #[test]
    fn test_last_owner_stays() {
        let mut access = load(&TestStore::default());
        let owner = add_owner(&mut access, 1, 0);
        add_by_invite(&mut access, 2, Role::Member).unwrap();
        assert_eq!(access.remove(owner), Err(Refusal::LastOwner));
        // Nor can the last owner turn itself into a member.
        assert_eq!(
            add_by_invite(&mut access, 1, Role::Member),
            Err(Refusal::LastOwner)
        );
        add_by_invite(&mut access, 3, Role::Owner).unwrap();
        assert_eq!(access.remove(owner), Ok(()));
    }

    #[test]
    fn test_removed_phone_is_gone_at_once_and_after_a_restart() {
        let store = TestStore::default();
        let mut access = load(&store);
        add_owner(&mut access, 1, 0);
        let member = add_by_invite(&mut access, 2, Role::Member).unwrap();
        assert!(access.is_enrolled(Requester::Phone(member)));
        access.remove(member).unwrap();
        assert!(!access.is_enrolled(Requester::Phone(member)));
        assert_eq!(access.remove(member), Err(Refusal::NotFound));
        assert!(!load(&store).is_enrolled(Requester::Phone(member)));
    }

    #[test]
    fn test_seventeenth_phone_is_refused() {
        let mut access = load(&TestStore::default());
        add_owner(&mut access, 1, 0);
        for number in 2..=16 {
            add_by_invite(&mut access, number, Role::Member).unwrap();
        }
        assert_eq!(
            add_by_invite(&mut access, 17, Role::Member),
            Err(Refusal::Full)
        );
        access.open_window(0);
        let code = access.setup_code.clone();
        let phone = TestPhone::new(17).new_phone("Extra");
        let rng = &mut TestRng::default();
        assert_eq!(
            access.enroll(PairingKind::SetupCode, &code, phone, 0, rng),
            Err(Refusal::Full)
        );
    }

    #[test]
    fn test_replaced_setup_code_stops_working() {
        let store = TestStore::default();
        let mut access = load(&store);
        let owner = add_owner(&mut access, 1, 0);
        let old = access.setup_code();
        let new = access.replace_setup_code(&mut TestRng::default()).unwrap();
        assert_ne!(old.code, new.code);
        assert_eq!(old.fingerprint, new.fingerprint);
        assert_eq!(load(&store).setup_code(), new);
        assert!(access.phone(owner).is_some());
        access.open_window(0);
        let phone = TestPhone::new(2).new_phone("Old code");
        let rng = &mut TestRng::default();
        assert_eq!(
            access.enroll(PairingKind::SetupCode, &old.code, phone, 0, rng),
            Err(Refusal::NotOpen)
        );
    }

    #[test]
    fn test_reset_forgets_phones_and_keeps_keys_and_setup_code() {
        let store = TestStore::default();
        let mut access = load(&store);
        add_owner(&mut access, 1, 0);
        access
            .invite(Role::Member, 0, &mut TestRng::default())
            .unwrap();
        let code = access.setup_code();
        access.forget_phones(&mut TestRng::default()).unwrap();
        for access in [access, load(&store)] {
            assert_eq!(access.phones().count(), 0);
            assert!(!access.pairing_open(0));
            assert_eq!(access.setup_code(), code);
        }
    }

    #[test]
    fn test_power_loss_during_a_reset_forgets_all_phones_or_none() {
        for writes in 0..6 {
            let store = TestStore::default();
            let mut access = load(&store);
            for number in 1..=3 {
                add_owner(&mut access, number, 0);
            }
            store.lose_power_after(writes);
            let _ = access.forget_phones(&mut TestRng::default());
            store.restore_power();
            let left = load(&store).phones().count();
            assert_eq!(left, if writes == 0 { 3 } else { 0 });
        }
    }

    #[test]
    fn test_failed_save_changes_nothing() {
        let store = TestStore::default();
        let mut access = load(&store);
        let owner = add_owner(&mut access, 1, 0);
        let before = access.setup_code();
        store.lose_power_after(0);
        let rng = &mut TestRng::default();
        assert_eq!(access.rename(owner, "New", rng), Err(Refusal::Storage));
        assert_eq!(access.replace_setup_code(rng), Err(Refusal::Storage));
        assert_eq!(
            add_by_invite(&mut access, 2, Role::Member),
            Err(Refusal::Storage)
        );
        store.restore_power();
        assert_eq!(access.phones().count(), 1);
        assert_eq!(access.phone(owner).unwrap().name, "Owner");
        assert_eq!(access.setup_code(), before);
        assert_eq!(load(&store).phones, access.phones);
    }

    #[test]
    fn test_power_loss_at_first_start_is_harmless() {
        let store = TestStore::default();
        store.lose_power_after(0);
        let rng = &mut TestRng::default();
        assert!(testing::load(store.clone(), StorageKey::DEVELOPMENT, rng).is_err());
        store.restore_power();
        let code = load(&store).setup_code();
        assert_eq!(load(&store).setup_code(), code);
    }

    #[test]
    fn test_damaged_phone_record_locks_out_only_that_phone() {
        let store = TestStore::default();
        let mut access = load(&store);
        let first = add_owner(&mut access, 1, 0);
        let second = add_owner(&mut access, 2, 0);
        store.damage(slot(0));
        let mut access = load(&store);
        assert!(access.phone(first).is_none());
        assert!(access.phone_keys(second).is_some());
        assert!(!access.pairing_open(0));
    }

    #[test]
    fn test_damaged_lock_record_stops_the_lock_from_loading() {
        let store = TestStore::default();
        add_owner(&mut load(&store), 1, 0);
        store.damage(LOCK_SLOT);
        let result = testing::load(
            store.clone(),
            StorageKey::DEVELOPMENT,
            &mut TestRng::default(),
        );
        assert_eq!(result.err(), Some(StoreError::Damaged));
    }

    #[test]
    fn test_swapped_records_are_refused() {
        let store = TestStore::default();
        let mut access = load(&store);
        add_owner(&mut access, 1, 0);
        add_by_invite(&mut access, 2, Role::Member).unwrap();
        store.swap(slot(0), slot(1));
        assert_eq!(load(&store).phones().count(), 0);
    }

    #[test]
    fn test_erased_lock_gets_new_keys_and_refuses_old_phones() {
        let store = TestStore::default();
        let mut access = load(&store);
        add_owner(&mut access, 1, 0);
        let old = access.setup_code();
        let fresh = load(&TestStore::default());
        assert_ne!(fresh.setup_code().fingerprint, old.fingerprint);
        assert_ne!(fresh.setup_code().code, old.code);
        assert_eq!(fresh.phones().count(), 0);

        // Even if only the lock's own record was lost.
        let mut partly = store.clone();
        partly.erase(LOCK_SLOT).unwrap();
        assert_eq!(load(&store).phones().count(), 0);
    }

    #[test]
    fn test_saved_records_do_not_show_the_setup_code() {
        let store = TestStore::default();
        let access = load(&store);
        let code = access.setup_code.as_bytes();
        for record in store.raw() {
            assert!(!record.windows(32).any(|part| part == code));
        }
    }
}
