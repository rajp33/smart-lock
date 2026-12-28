//! The handshake that starts every session, for the lock and for phones.
//!
//! It is the Noise pattern `hybridNKpsk2`: the phone knows the lock's public
//! keys, and both know a secret. That is the phone's own secret on everyday
//! connections, and the setup code or invite when pairing. The phone then signs
//! the result, so the lock knows which phone it is.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use clatter::crypto::cipher::AesGcm;
use clatter::crypto::dh::X25519;
use clatter::crypto::hash::Sha256;
use clatter::handshakepattern::noise_hybrid_nk_psk2;
use clatter::traits::{Handshaker, Rng};
use clatter::transportstate::TransportState;
use clatter::{HybridHandshakeCore, HybridHandshakeParams};

use super::crypto::{
    LockKeys, LockPublicKeys, MlKem768, PHONE_PUBLIC_LEN, PairingKind, PhoneKeys, SIGNATURES_LEN,
    Secret,
};
use super::message::Kind;
use crate::permission::PhoneId;

/// Length of the tag that every encrypted message ends with.
pub const TAG_LEN: usize = 16;
/// Length of a hello from an enrolled phone.
pub const HELLO_LEN: usize = 2_328;
/// Length of a hello when pairing.
pub const PAIRING_HELLO_LEN: usize = 2_320;
/// Length of the lock's reply.
pub const REPLY_LEN: usize = 2_320;
/// Length of an enrolled phone's encrypted signatures.
pub const PROOF_LEN: usize = SIGNATURES_LEN + TAG_LEN;
/// Longest phone name in bytes.
pub const MAX_NAME_LEN: usize = 24;
/// Length of an encrypted enrollment without the name.
const MIN_ENROLL_LEN: usize = 1 + PHONE_PUBLIC_LEN + SIGNATURES_LEN + TAG_LEN;
/// Longest encrypted enrollment.
pub const MAX_ENROLL_LEN: usize = MIN_ENROLL_LEN + MAX_NAME_LEN;

type Handshake<R> = HybridHandshakeCore<X25519, MlKem768, MlKem768, AesGcm, Sha256, R>;

/// How a phone starts a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Entry {
    /// As an enrolled phone.
    Enrolled,
    /// To be enrolled.
    Pairing(PairingKind),
}

impl Entry {
    /// The kind of message that starts this entry.
    pub const fn hello_kind(self) -> Kind {
        match self {
            Entry::Enrolled => Kind::Hello,
            Entry::Pairing(PairingKind::SetupCode) => Kind::HelloSetup,
            Entry::Pairing(PairingKind::Invite) => Kind::HelloInvite,
        }
    }

    /// Both sides mix this in, so a changed version or entry makes them fail.
    const fn prologue(self) -> &'static [u8] {
        match self {
            Entry::Enrolled => b"smartlock/1 session",
            Entry::Pairing(PairingKind::SetupCode) => b"smartlock/1 setup",
            Entry::Pairing(PairingKind::Invite) => b"smartlock/1 invite",
        }
    }

    /// The exact length of the hello.
    pub const fn hello_len(self) -> usize {
        match self {
            Entry::Enrolled => HELLO_LEN,
            Entry::Pairing(_) => PAIRING_HELLO_LEN,
        }
    }

    /// The text the phone signs: its purpose and this session's hash.
    fn signed_text(self, hash: &[u8]) -> Vec<u8> {
        let purpose: &[u8] = match self {
            Entry::Enrolled => b"smartlock/1 auth",
            Entry::Pairing(_) => b"smartlock/1 enroll",
        };
        [purpose, hash].concat()
    }
}

/// What kind of device a phone is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[serde(rename_all = "lowercase")]
#[repr(u8)]
pub enum Platform {
    /// Something else.
    Other = 0,
    /// A Mac.
    Mac = 1,
    /// A Windows computer.
    Windows = 2,
    /// A Linux or ChromeOS computer.
    Linux = 3,
    /// An Android phone or tablet.
    Android = 4,
}

impl Platform {
    /// Read a stored or received value. Unknown values become [`Platform::Other`].
    pub const fn from_byte(byte: u8) -> Self {
        match byte {
            1 => Platform::Mac,
            2 => Platform::Windows,
            3 => Platform::Linux,
            4 => Platform::Android,
            _ => Platform::Other,
        }
    }
}

/// Whether `name` can be shown safely and fits.
pub fn is_valid_name(name: &str) -> bool {
    name.len() <= MAX_NAME_LEN && !name.trim().is_empty() && !name.chars().any(char::is_control)
}

/// A phone that wants to be enrolled, with its signatures checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPhone {
    /// Its public keys.
    pub keys: PhoneKeys,
    /// The name it chose.
    pub name: String,
    /// The kind of device.
    pub platform: Platform,
}

/// An encrypted connection. Messages must arrive complete and in order.
pub struct Channel {
    transport: TransportState<AesGcm, Sha256>,
}

impl Channel {
    /// Encrypt a message.
    pub fn seal(&mut self, message: &[u8]) -> Option<Vec<u8>> {
        self.transport.send_vec(message).ok()
    }

    /// Decrypt a message. `None` if it was changed, repeated or out of order;
    /// the connection must end then.
    pub fn open(&mut self, sealed: &[u8]) -> Option<Vec<u8>> {
        if sealed.len() < TAG_LEN {
            return None;
        }
        self.transport.receive_vec(sealed).ok()
    }

    fn hash(&self) -> [u8; 32] {
        *self.transport.get_handshake_hash()
    }
}

/// Which secret the lock should use for a hello.
pub enum Secrets {
    /// The secrets of all enrolled phones.
    Phones(Vec<(PhoneId, Secret)>),
    /// The setup code or the current invite.
    Pairing(PairingKind, Secret),
}

impl Secrets {
    /// How the phone starts its session.
    pub const fn entry(&self) -> Entry {
        match self {
            Secrets::Phones(_) => Entry::Enrolled,
            Secrets::Pairing(kind, _) => Entry::Pairing(*kind),
        }
    }
}

/// A session where the lock has replied and waits for the phone's proof.
pub struct Pending {
    channel: Channel,
    entry: Entry,
    phone: Option<PhoneId>,
}

impl Pending {
    /// The phone that says hello, unless it is pairing. Not proved yet.
    pub const fn claimed_phone(&self) -> Option<PhoneId> {
        self.phone
    }
}

/// Lock: read a hello and make the reply.
///
/// This is slow and needs most of the calculation thread's stack.
pub fn answer_hello<R: Rng>(
    keys: &LockKeys,
    secrets: &Secrets,
    hello: &[u8],
) -> Option<(Vec<u8>, Pending)> {
    let entry = secrets.entry();
    if hello.len() != entry.hello_len() {
        return None;
    }
    let params = HybridHandshakeParams::new(noise_hybrid_nk_psk2(), false)
        .with_prologue(entry.prologue())
        .with_s(keys.classic.clone())
        .with_s_kem(keys.kem.clone());
    let mut handshake = Handshake::<R>::new(params).ok()?;

    let mut payload = vec![0; hello.len()];
    let read = handshake.read_message(hello, &mut payload).ok()?;
    let payload = &payload[..read];

    let (phone, secret) = match secrets {
        Secrets::Phones(phones) => {
            let claimed = PhoneId(payload.try_into().ok()?);
            let (_, secret) = phones.iter().find(|(id, _)| *id == claimed)?;
            (Some(claimed), secret)
        }
        Secrets::Pairing(_, code) => (None, code),
    };
    handshake.push_psk(secret.as_bytes());
    let mut reply = vec![0; REPLY_LEN];
    let written = handshake.write_message(&[], &mut reply).ok()?;
    if written != REPLY_LEN {
        return None;
    }
    let channel = Channel {
        transport: handshake.finalize().ok()?,
    };
    Some((
        reply,
        Pending {
            channel,
            entry,
            phone,
        },
    ))
}

/// Lock: check an enrolled phone's proof against its saved keys.
///
/// This is slow and needs most of the calculation thread's stack.
pub fn check_proof(mut pending: Pending, sealed: &[u8], keys: &PhoneKeys) -> Option<Channel> {
    if pending.phone != Some(keys.id()) {
        return None;
    }
    let signatures = pending.channel.open(sealed)?;
    let text = pending.entry.signed_text(pending.channel.hash().as_ref());
    keys.verify(&text, &signatures).then_some(pending.channel)
}

/// Lock: check the proof of a phone that is pairing.
///
/// This is slow and needs most of the calculation thread's stack.
pub fn check_enrollment(mut pending: Pending, sealed: &[u8]) -> Option<(Channel, NewPhone)> {
    if pending.entry == Entry::Enrolled
        || !(MIN_ENROLL_LEN..=MAX_ENROLL_LEN).contains(&sealed.len())
    {
        return None;
    }
    let message = pending.channel.open(sealed)?;
    let (&platform, rest) = message.split_first()?;
    let (keys, rest) = rest.split_at_checked(PHONE_PUBLIC_LEN)?;
    let (signatures, name) = rest.split_at_checked(SIGNATURES_LEN)?;
    let name = core::str::from_utf8(name).ok()?;
    if !is_valid_name(name) {
        return None;
    }
    let keys = PhoneKeys::from_bytes(keys)?;
    let text = pending.entry.signed_text(pending.channel.hash().as_ref());
    if !keys.verify(&text, signatures) {
        return None;
    }
    let phone = NewPhone {
        keys,
        name: String::from(name),
        platform: Platform::from_byte(platform),
    };
    Some((pending.channel, phone))
}

/// Phone: a session that waits for the lock's reply.
pub struct PhoneHandshake<R: Rng> {
    handshake: Handshake<R>,
    entry: Entry,
}

/// Phone: a session where the lock has proved itself.
pub struct PhoneSession {
    channel: Channel,
    entry: Entry,
}

impl<R: Rng> PhoneHandshake<R> {
    /// Start a session. Returns the hello to send.
    ///
    /// `phone` is this phone's id, or `None` when pairing.
    pub fn start(
        lock: &LockPublicKeys,
        entry: Entry,
        phone: Option<PhoneId>,
        secret: &Secret,
    ) -> Option<(Vec<u8>, Self)> {
        if phone.is_some() != (entry == Entry::Enrolled) {
            return None;
        }
        let params = HybridHandshakeParams::new(noise_hybrid_nk_psk2(), true)
            .with_prologue(entry.prologue())
            .with_rs(lock.classic())
            .with_rs_kem(lock.kem());
        let mut handshake = Handshake::<R>::new(params).ok()?;
        handshake.push_psk(secret.as_bytes());
        let mut hello = vec![0; entry.hello_len()];
        let payload = phone.as_ref().map_or(&[][..], |id| &id.0);
        let written = handshake.write_message(payload, &mut hello).ok()?;
        (written == hello.len()).then_some((hello, Self { handshake, entry }))
    }

    /// Read the lock's reply. `None` if it isn't the real lock, or if the lock
    /// used a different secret. Nothing must be signed then.
    pub fn read_reply(mut self, reply: &[u8]) -> Option<PhoneSession> {
        if reply.len() != REPLY_LEN {
            return None;
        }
        self.handshake
            .read_message(reply, &mut vec![0; reply.len()])
            .ok()?;
        Some(PhoneSession {
            channel: Channel {
                transport: self.handshake.finalize().ok()?,
            },
            entry: self.entry,
        })
    }
}

impl PhoneSession {
    /// The text to sign with both of the phone's keys.
    pub fn text_to_sign(&self) -> Vec<u8> {
        self.entry.signed_text(self.channel.hash().as_ref())
    }

    /// Prove an enrolled phone. Returns the message to send and the channel.
    pub fn prove(mut self, signatures: &[u8]) -> Option<(Vec<u8>, Channel)> {
        if self.entry != Entry::Enrolled || signatures.len() != SIGNATURES_LEN {
            return None;
        }
        Some((self.channel.seal(signatures)?, self.channel))
    }

    /// Ask to be enrolled. Returns the message to send and the channel.
    pub fn enroll(mut self, phone: &NewPhone, signatures: &[u8]) -> Option<(Vec<u8>, Channel)> {
        if self.entry == Entry::Enrolled
            || signatures.len() != SIGNATURES_LEN
            || !is_valid_name(&phone.name)
        {
            return None;
        }
        let message = [
            &[phone.platform as u8],
            phone.keys.as_bytes(),
            signatures,
            phone.name.as_bytes(),
        ]
        .concat();
        Some((self.channel.seal(&message)?, self.channel))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::testing::{TestPhone, TestRng};

    fn lock() -> LockKeys {
        LockKeys::generate(&mut TestRng::default()).unwrap()
    }

    fn phones(list: &[&TestPhone]) -> Secrets {
        Secrets::Phones(
            list.iter()
                .map(|phone| (phone.id(), phone.secret()))
                .collect(),
        )
    }

    fn hello(lock: &LockKeys, phone: &TestPhone) -> (Vec<u8>, PhoneHandshake<TestRng>) {
        PhoneHandshake::start(
            &lock.public(),
            Entry::Enrolled,
            Some(phone.id()),
            &phone.secret(),
        )
        .unwrap()
    }

    /// Run the handshake up to the proof.
    fn proof(lock: &LockKeys, phone: &TestPhone) -> (Pending, Vec<u8>, Channel) {
        let (hello, waiting) = hello(lock, phone);
        let (reply, pending) = answer_hello::<TestRng>(lock, &phones(&[phone]), &hello).unwrap();
        let session = waiting.read_reply(&reply).unwrap();
        let signatures = phone.sign(&session.text_to_sign());
        let (proof, channel) = session.prove(&signatures).unwrap();
        (pending, proof, channel)
    }

    #[test]
    fn test_enrolled_phone_and_lock_agree() {
        let (lock, phone) = (lock(), TestPhone::new(1));
        let (pending, proof, mut at_phone) = proof(&lock, &phone);
        assert_eq!(proof.len(), PROOF_LEN);
        assert_eq!(pending.claimed_phone(), Some(phone.id()));
        let mut at_lock = check_proof(pending, &proof, &phone.keys()).unwrap();
        let sealed = at_phone.seal(b"ping").unwrap();
        assert_eq!(at_lock.open(&sealed).unwrap(), b"ping");
        let sealed = at_lock.seal(b"pong").unwrap();
        assert_eq!(at_phone.open(&sealed).unwrap(), b"pong");
    }

    #[test]
    fn test_replayed_altered_or_reordered_message_is_refused() {
        let (lock, phone) = (lock(), TestPhone::new(1));
        let open = |change: fn(&mut Channel, &mut Channel) -> Option<Vec<u8>>| {
            let (pending, proof, mut at_phone) = proof(&lock, &phone);
            let mut at_lock = check_proof(pending, &proof, &phone.keys()).unwrap();
            change(&mut at_phone, &mut at_lock)
        };
        assert!(
            open(|phone, lock| {
                let sealed = phone.seal(b"unlock").unwrap();
                lock.open(&sealed).unwrap();
                lock.open(&sealed)
            })
            .is_none()
        );
        assert!(
            open(|phone, lock| {
                let mut sealed = phone.seal(b"unlock").unwrap();
                sealed[2] ^= 1;
                lock.open(&sealed)
            })
            .is_none()
        );
        assert!(
            open(|phone, lock| {
                let _held_back = phone.seal(b"first").unwrap();
                lock.open(&phone.seal(b"second").unwrap())
            })
            .is_none()
        );
    }

    #[test]
    fn test_unknown_phone_and_wrong_secret_are_refused() {
        let (lock, known, stranger) = (lock(), TestPhone::new(1), TestPhone::new(2));
        let (message, _) = hello(&lock, &stranger);
        assert!(answer_hello::<TestRng>(&lock, &phones(&[&known]), &message).is_none());

        // A stranger who knows an enrolled id, but not its secret, gets a reply
        // that it can't read.
        let (message, waiting) = PhoneHandshake::<TestRng>::start(
            &lock.public(),
            Entry::Enrolled,
            Some(known.id()),
            &stranger.secret(),
        )
        .unwrap();
        let (reply, pending) =
            answer_hello::<TestRng>(&lock, &phones(&[&known]), &message).unwrap();
        assert!(waiting.read_reply(&reply).is_none());
        assert!(check_proof(pending, &[0; PROOF_LEN], &known.keys()).is_none());
    }

    #[test]
    fn test_fake_lock_fails_before_the_phone_signs() {
        let (real, other, phone) = (lock(), lock(), TestPhone::new(1));
        // A fake that has only one of the real lock's two private keys.
        let half = |classic: &LockKeys, kem: &LockKeys| LockKeys {
            classic: classic.classic.clone(),
            kem: kem.kem.clone(),
        };
        for fake in [half(&real, &other), half(&other, &real)] {
            let (hello, _) = hello(&real, &phone);
            assert!(answer_hello::<TestRng>(&fake, &phones(&[&phone]), &hello).is_none());
        }
        // A made-up reply fails on the phone.
        let (_, waiting) = hello(&real, &phone);
        assert!(waiting.read_reply(&[7; REPLY_LEN]).is_none());
    }

    #[test]
    fn test_signature_from_another_session_is_refused() {
        let (lock, phone) = (lock(), TestPhone::new(1));
        let (hello_1, waiting_1) = hello(&lock, &phone);
        let (reply, _) = answer_hello::<TestRng>(&lock, &phones(&[&phone]), &hello_1).unwrap();
        let old = phone.sign(&waiting_1.read_reply(&reply).unwrap().text_to_sign());

        let (hello_2, waiting_2) = hello(&lock, &phone);
        let (reply, pending) =
            answer_hello::<TestRng>(&lock, &phones(&[&phone]), &hello_2).unwrap();
        let (proof, _) = waiting_2.read_reply(&reply).unwrap().prove(&old).unwrap();
        assert!(check_proof(pending, &proof, &phone.keys()).is_none());
    }

    #[test]
    fn test_proof_is_refused_for_another_phones_keys() {
        let (lock, phone, other) = (lock(), TestPhone::new(1), TestPhone::new(2));
        let (pending, proof, _) = proof(&lock, &phone);
        assert!(check_proof(pending, &proof, &other.keys()).is_none());
    }

    #[test]
    fn test_different_protocol_version_fails() {
        let lock = lock();
        let params = HybridHandshakeParams::new(noise_hybrid_nk_psk2(), true)
            .with_prologue(b"smartlock/2 session")
            .with_rs(lock.public().classic())
            .with_rs_kem(lock.public().kem());
        let mut newer = Handshake::<TestRng>::new(params).unwrap();
        let phone = TestPhone::new(1);
        let mut hello = vec![0; HELLO_LEN];
        newer.write_message(&phone.id().0, &mut hello).unwrap();
        assert!(answer_hello::<TestRng>(&lock, &phones(&[&phone]), &hello).is_none());
    }

    #[test]
    fn test_pairing_with_the_right_and_wrong_code() {
        let (lock, phone, code) = (lock(), TestPhone::new(1), Secret::from([5; 32]));
        let entry = Entry::Pairing(PairingKind::SetupCode);
        let secrets = Secrets::Pairing(PairingKind::SetupCode, code.clone());
        let start = |code: &Secret, entry| {
            PhoneHandshake::<TestRng>::start(&lock.public(), entry, None, code).unwrap()
        };

        let (hello, waiting) = start(&code, entry);
        assert_eq!(hello.len(), PAIRING_HELLO_LEN);
        let (reply, pending) = answer_hello::<TestRng>(&lock, &secrets, &hello).unwrap();
        let session = waiting.read_reply(&reply).unwrap();
        let signatures = phone.sign(&session.text_to_sign());
        let new = phone.new_phone("Raj's Mac");
        let (sealed, _) = session.enroll(&new, &signatures).unwrap();
        let (_, enrolled) = check_enrollment(pending, &sealed).unwrap();
        assert_eq!(enrolled, new);

        let (hello, waiting) = start(&Secret::from([6; 32]), entry);
        let (reply, _) = answer_hello::<TestRng>(&lock, &secrets, &hello).unwrap();
        assert!(waiting.read_reply(&reply).is_none());

        // An invite can't be passed off as the setup code.
        let (hello, _) = start(&code, Entry::Pairing(PairingKind::Invite));
        assert!(answer_hello::<TestRng>(&lock, &secrets, &hello).is_none());
    }

    #[test]
    fn test_longest_enrollment_is_the_documented_limit() {
        assert_eq!(MAX_ENROLL_LEN, super::super::message::MAX_BEFORE_ACCEPTANCE);
    }

    #[test]
    fn test_names_that_cannot_be_shown_are_refused() {
        assert!(is_valid_name("Raj's Mac \"16\" 💻"));
        for name in ["", "  ", "a\nb", "this name is longer than 24 bytes"] {
            assert!(!is_valid_name(name), "{name:?}");
        }
    }
}
