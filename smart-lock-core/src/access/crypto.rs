//! Keys and signatures, for the lock and for phones.
//!
//! ML-KEM and ML-DSA protect against quantum computers. X25519 and P-256 stay
//! beside them, so one broken method or package isn't enough to open the door.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use clatter::KeyPair;
use clatter::bytearray::{ByteArray, HeapArray, SensitiveByteArray};
use clatter::crypto::kem::rust_crypto_ml_kem::MlKem768 as LibraryMlKem768;
use clatter::error::{DhResult, KemResult};
use clatter::traits::{CryptoComponent, Dh, Kem, Rng};
use ml_dsa::{MlDsa65, Signature as MlDsaSignature, VerifyingKey as MlDsaKey};
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature as P256Signature, VerifyingKey as P256Key};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::permission::PhoneId;

/// Length of an X25519 key.
const X25519_LEN: usize = 32;
/// Length of an ML-KEM-768 public key.
const ML_KEM_PUBLIC_LEN: usize = 1_184;
/// Length of an ML-KEM-768 private key.
const ML_KEM_SECRET_LEN: usize = 2_400;
/// Length of the lock's two public keys together.
pub const LOCK_PUBLIC_LEN: usize = X25519_LEN + ML_KEM_PUBLIC_LEN;
/// Length of the lock's saved keys.
pub const LOCK_SAVED_LEN: usize = 2 * X25519_LEN + ML_KEM_SECRET_LEN;

/// Length of an ML-DSA-65 public key.
pub const ML_DSA_PUBLIC_LEN: usize = 1_952;
/// Length of an ML-DSA-65 signature.
pub const ML_DSA_SIGNATURE_LEN: usize = 3_309;
/// Length of a compressed P-256 public key.
pub const P256_PUBLIC_LEN: usize = 33;
/// Length of a P-256 signature.
pub const P256_SIGNATURE_LEN: usize = 64;
/// Length of a phone's two public keys together.
pub const PHONE_PUBLIC_LEN: usize = ML_DSA_PUBLIC_LEN + P256_PUBLIC_LEN;
/// Length of a phone's two signatures together.
pub const SIGNATURES_LEN: usize = ML_DSA_SIGNATURE_LEN + P256_SIGNATURE_LEN;

/// A 32-byte secret: a phone secret, the setup code or an invite.
///
/// It is erased from memory when dropped and never printed.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct Secret([u8; 32]);

impl Secret {
    /// Make a new random secret.
    pub fn random(rng: &mut impl rand_core::CryptoRngCore) -> Self {
        let mut bytes = [0; 32];
        rng.fill_bytes(&mut bytes);
        Self(bytes)
    }

    /// The secret's bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl From<[u8; 32]> for Secret {
    fn from(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl core::fmt::Debug for Secret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Secret")
    }
}

impl PartialEq for Secret {
    fn eq(&self, other: &Self) -> bool {
        self.0.ct_eq(&other.0).into()
    }
}

/// X25519 from a newer package than the one that comes with the handshake
/// library, which has a known fault on some computers.
#[derive(Clone)]
pub struct X25519;

impl CryptoComponent for X25519 {
    fn name() -> &'static str {
        "25519"
    }
}

impl Dh for X25519 {
    type PrivateKey = SensitiveByteArray<[u8; X25519_LEN]>;
    type PubKey = [u8; X25519_LEN];
    type Output = SensitiveByteArray<[u8; X25519_LEN]>;

    fn genkey_rng<R: Rng>(rng: &mut R) -> DhResult<KeyPair<Self::PubKey, Self::PrivateKey>> {
        let mut bytes = Zeroizing::new([0; X25519_LEN]);
        rng.fill_bytes(&mut *bytes);
        let secret = Self::PrivateKey::from_slice(&*bytes);
        Ok(KeyPair {
            public: Self::pubkey(&secret),
            secret,
        })
    }

    fn pubkey(secret: &Self::PrivateKey) -> Self::PubKey {
        PublicKey::from(&StaticSecret::from(**secret)).to_bytes()
    }

    fn dh(secret: &Self::PrivateKey, public: &Self::PubKey) -> DhResult<Self::Output> {
        let shared = StaticSecret::from(**secret).diffie_hellman(&PublicKey::from(*public));
        Ok(Self::Output::from_slice(shared.as_bytes()))
    }
}

/// ML-KEM-768 with each operation in a stack frame of its own.
///
/// Used directly, the library's version is merged into the handshake, and the
/// stack space of its operations adds up to more than the lock can spare.
#[derive(Clone)]
pub struct MlKem768;

impl CryptoComponent for MlKem768 {
    fn name() -> &'static str {
        LibraryMlKem768::name()
    }
}

impl Kem for MlKem768 {
    type SecretKey = SensitiveByteArray<HeapArray<ML_KEM_SECRET_LEN>>;
    type PubKey = HeapArray<ML_KEM_PUBLIC_LEN>;
    type Ct = HeapArray<1_088>;
    type Ss = SensitiveByteArray<[u8; 32]>;

    #[inline(never)]
    fn genkey_rng<R: Rng>(rng: &mut R) -> KemResult<KeyPair<Self::PubKey, Self::SecretKey>> {
        LibraryMlKem768::genkey_rng(rng)
    }

    #[inline(never)]
    fn encapsulate<R: Rng>(pk: &[u8], rng: &mut R) -> KemResult<(Self::Ct, Self::Ss)> {
        LibraryMlKem768::encapsulate(pk, rng)
    }

    #[inline(never)]
    fn decapsulate(ct: &[u8], sk: &[u8]) -> KemResult<Self::Ss> {
        LibraryMlKem768::decapsulate(ct, sk)
    }
}

/// The lock's long-term keys, both halves.
pub struct LockKeys {
    pub(super) classic: KeyPair<<X25519 as Dh>::PubKey, <X25519 as Dh>::PrivateKey>,
    pub(super) kem: KeyPair<<MlKem768 as Kem>::PubKey, <MlKem768 as Kem>::SecretKey>,
}

impl LockKeys {
    /// Make new keys. `None` if the random source fails.
    pub fn generate<R: Rng>(rng: &mut R) -> Option<Self> {
        Some(Self {
            classic: X25519::genkey_rng(rng).ok()?,
            kem: MlKem768::genkey_rng(rng).ok()?,
        })
    }

    /// The keys as they are saved. Seal this before it leaves memory.
    pub fn to_saved(&self) -> Vec<u8> {
        let mut saved = Vec::with_capacity(LOCK_SAVED_LEN);
        saved.extend_from_slice(self.classic.public.as_slice());
        saved.extend_from_slice(self.classic.secret.as_slice());
        saved.extend_from_slice(self.kem.secret.as_slice());
        saved
    }

    /// Load saved keys. `None` if the length is wrong.
    pub fn from_saved(saved: &[u8]) -> Option<Self> {
        if saved.len() != LOCK_SAVED_LEN {
            return None;
        }
        let (classic, kem) = saved.split_at(2 * X25519_LEN);
        let (public, secret) = classic.split_at(X25519_LEN);
        // An ML-KEM private key contains its public key after the first part.
        let kem_public = &kem[1_152..1_152 + ML_KEM_PUBLIC_LEN];
        Some(Self {
            classic: KeyPair {
                public: ByteArray::from_slice(public),
                secret: ByteArray::from_slice(secret),
            },
            kem: KeyPair {
                public: ByteArray::from_slice(kem_public),
                secret: ByteArray::from_slice(kem),
            },
        })
    }

    /// The public half, which phones read while pairing is open.
    pub fn public(&self) -> LockPublicKeys {
        let mut bytes = Vec::with_capacity(LOCK_PUBLIC_LEN);
        bytes.extend_from_slice(self.classic.public.as_slice());
        bytes.extend_from_slice(self.kem.public.as_slice());
        LockPublicKeys(bytes)
    }
}

/// The lock's two public keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockPublicKeys(Vec<u8>);

impl LockPublicKeys {
    /// Take the keys as a phone receives them. `None` if the length is wrong.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        (bytes.len() == LOCK_PUBLIC_LEN).then(|| Self(bytes.to_vec()))
    }

    /// The keys, X25519 first.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// What the QR code holds, so a phone can recognise the real lock.
    pub fn fingerprint(&self) -> [u8; 32] {
        Sha256::digest(&self.0).into()
    }

    pub(super) fn classic(&self) -> <X25519 as Dh>::PubKey {
        ByteArray::from_slice(&self.0[..X25519_LEN])
    }

    pub(super) fn kem(&self) -> <MlKem768 as Kem>::PubKey {
        ByteArray::from_slice(&self.0[X25519_LEN..])
    }
}

/// A phone's two public keys, ML-DSA-65 first and then P-256.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneKeys(Vec<u8>);

impl PhoneKeys {
    /// Take the keys as a phone sends them. `None` if the length is wrong.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        (bytes.len() == PHONE_PUBLIC_LEN).then(|| Self(bytes.to_vec()))
    }

    /// Both keys.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The phone's id.
    pub fn id(&self) -> PhoneId {
        let digest: [u8; 32] = Sha256::digest(&self.0).into();
        let mut id = [0; 8];
        id.copy_from_slice(&digest[..8]);
        PhoneId(id)
    }

    /// Whether both signatures over `text` are right.
    ///
    /// This takes a while on the lock, and needs most of the calculation
    /// thread's stack.
    pub fn verify(&self, text: &[u8], signatures: &[u8]) -> bool {
        if signatures.len() != SIGNATURES_LEN {
            return false;
        }
        let (ml_dsa_key, p256_key) = self.0.split_at(ML_DSA_PUBLIC_LEN);
        let (ml_dsa, p256) = signatures.split_at(ML_DSA_SIGNATURE_LEN);
        verify_ml_dsa(ml_dsa_key, text, b"", ml_dsa) && verify_p256(p256_key, text, p256)
    }
}

/// Check an ML-DSA-65 signature.
///
/// Each step has a stack frame of its own, so their stack space doesn't add up.
pub(super) fn verify_ml_dsa(key: &[u8], text: &[u8], context: &[u8], signature: &[u8]) -> bool {
    let (Some(signature), Some(key)) = (decode_ml_dsa_signature(signature), decode_ml_dsa_key(key))
    else {
        return false;
    };
    run_ml_dsa(&key, text, context, &signature)
}

#[inline(never)]
fn decode_ml_dsa_signature(signature: &[u8]) -> Option<Box<MlDsaSignature<MlDsa65>>> {
    MlDsaSignature::decode(signature.try_into().ok()?).map(Box::new)
}

#[inline(never)]
fn decode_ml_dsa_key(key: &[u8]) -> Option<Box<MlDsaKey<MlDsa65>>> {
    Some(Box::new(MlDsaKey::decode(key.try_into().ok()?)))
}

#[inline(never)]
fn run_ml_dsa(
    key: &MlDsaKey<MlDsa65>,
    text: &[u8],
    context: &[u8],
    signature: &MlDsaSignature<MlDsa65>,
) -> bool {
    key.verify_with_context(text, context, signature)
}

#[inline(never)]
fn verify_p256(key: &[u8], text: &[u8], signature: &[u8]) -> bool {
    let (Ok(key), Ok(signature)) = (
        P256Key::from_sec1_bytes(key),
        P256Signature::from_slice(signature),
    ) else {
        return false;
    };
    key.verify(text, &signature).is_ok()
}

/// How a phone joins the lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum PairingKind {
    /// With the setup code on the lock, after the button was held.
    SetupCode,
    /// With a one-time code from an owner.
    Invite,
}

/// The contents of a pairing QR code.
#[derive(Debug, Clone, PartialEq)]
pub struct PairingCode {
    /// Setup code or invite.
    pub kind: PairingKind,
    /// The [`LockPublicKeys::fingerprint`] of the lock.
    pub fingerprint: [u8; 32],
    /// The secret half.
    pub code: Secret,
}

impl PairingCode {
    /// The text to put in the QR code.
    pub fn to_text(&self) -> String {
        let mut text = String::from(match self.kind {
            PairingKind::SetupCode => "SL1S",
            PairingKind::Invite => "SL1I",
        });
        let mut bytes = [0; 64];
        bytes[..32].copy_from_slice(&self.fingerprint);
        bytes[32..].copy_from_slice(self.code.as_bytes());
        URL_SAFE_NO_PAD.encode_string(bytes, &mut text);
        bytes.zeroize();
        text
    }

    /// Read the text of a QR code. `None` if it isn't one of ours.
    pub fn from_text(text: &str) -> Option<Self> {
        let (kind, encoded) = if let Some(rest) = text.strip_prefix("SL1S") {
            (PairingKind::SetupCode, rest)
        } else {
            (PairingKind::Invite, text.strip_prefix("SL1I")?)
        };
        let mut bytes = [0; 64];
        if URL_SAFE_NO_PAD.decode_slice(encoded, &mut bytes).ok()? != bytes.len() {
            return None;
        }
        let (fingerprint, code) = bytes.split_at(32);
        let result = Self {
            kind,
            fingerprint: fingerprint.try_into().ok()?,
            code: Secret(code.try_into().ok()?),
        };
        bytes.zeroize();
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::testing::{TestPhone, TestRng};

    /// Always gives the same bytes.
    #[derive(Clone, Default)]
    struct FixedRng;

    thread_local! {
        static FIXED: core::cell::RefCell<Vec<u8>> = const { core::cell::RefCell::new(Vec::new()) };
    }

    impl rand_core::RngCore for FixedRng {
        fn next_u32(&mut self) -> u32 {
            unreachable!()
        }
        fn next_u64(&mut self) -> u64 {
            unreachable!()
        }
        fn fill_bytes(&mut self, bytes: &mut [u8]) {
            FIXED.with_borrow(|fixed| bytes.copy_from_slice(fixed));
        }
        fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), rand_core::Error> {
            self.fill_bytes(bytes);
            Ok(())
        }
    }

    impl rand_core::CryptoRng for FixedRng {}

    fn nist_examples() -> serde_json::Value {
        serde_json::from_str(include_str!("nist_examples.json")).unwrap()
    }

    fn hex(value: &serde_json::Value) -> Vec<u8> {
        let text = value.as_str().unwrap();
        (0..text.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
            .collect()
    }

    /// The example in RFC 7748, section 6.1.
    #[test]
    fn test_x25519_matches_the_published_example() {
        fn hex(text: &str) -> [u8; 32] {
            core::array::from_fn(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap())
        }
        let alice = SensitiveByteArray::from_slice(&hex(
            "77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a",
        ));
        let bob = SensitiveByteArray::from_slice(&hex(
            "5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb",
        ));
        let shared = hex("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742");
        let (alice_public, bob_public) = (X25519::pubkey(&alice), X25519::pubkey(&bob));
        assert_eq!(
            alice_public,
            hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a")
        );
        assert_eq!(*X25519::dh(&alice, &bob_public).unwrap(), shared);
        assert_eq!(*X25519::dh(&bob, &alice_public).unwrap(), shared);
    }

    #[test]
    fn test_ml_kem_gives_the_published_results() {
        let examples = nist_examples();
        for case in examples["encapsulate"].as_array().unwrap() {
            FIXED.set(hex(&case["m"]));
            let (ct, ss) = MlKem768::encapsulate(&hex(&case["ek"]), &mut FixedRng).unwrap();
            assert_eq!(ct.as_slice(), hex(&case["c"]), "{}", case["tcId"]);
            assert_eq!(ss.as_slice(), hex(&case["k"]), "{}", case["tcId"]);
        }
        // Includes changed messages, which must give the published wrong secret.
        for case in examples["decapsulate"].as_array().unwrap() {
            let ss = MlKem768::decapsulate(&hex(&case["c"]), &hex(&case["dk"])).unwrap();
            assert_eq!(ss.as_slice(), hex(&case["k"]), "{}", case["tcId"]);
        }
    }

    #[test]
    fn test_ml_dsa_gives_the_published_results() {
        for case in nist_examples()["verify"].as_array().unwrap() {
            let passed = verify_ml_dsa(
                &hex(&case["pk"]),
                &hex(&case["message"]),
                &hex(&case["context"]),
                &hex(&case["signature"]),
            );
            assert_eq!(passed, case["testPassed"], "{}", case["tcId"]);
        }
    }

    #[test]
    fn test_saved_lock_keys_come_back_the_same() {
        let keys = LockKeys::generate(&mut TestRng::default()).unwrap();
        let loaded = LockKeys::from_saved(&keys.to_saved()).unwrap();
        assert_eq!(loaded.public(), keys.public());
        assert_eq!(loaded.to_saved(), keys.to_saved());
        assert!(LockKeys::from_saved(&keys.to_saved()[1..]).is_none());
    }

    #[test]
    fn test_both_signatures_are_required() {
        let phone = TestPhone::new(1);
        let good = phone.sign(b"text");
        assert!(phone.keys().verify(b"text", &good));
        assert!(!phone.keys().verify(b"other text", &good));

        let mut bad_ml_dsa = good.clone();
        bad_ml_dsa[100] ^= 1;
        assert!(!phone.keys().verify(b"text", &bad_ml_dsa));

        let mut bad_p256 = good.clone();
        bad_p256[ML_DSA_SIGNATURE_LEN + 10] ^= 1;
        assert!(!phone.keys().verify(b"text", &bad_p256));
        assert!(!phone.keys().verify(b"text", &good[..ML_DSA_SIGNATURE_LEN]));

        // One right signature from another phone's key isn't enough either.
        let mut mixed = TestPhone::new(2).sign(b"text");
        mixed[..ML_DSA_SIGNATURE_LEN].copy_from_slice(&good[..ML_DSA_SIGNATURE_LEN]);
        assert!(!phone.keys().verify(b"text", &mixed));
    }

    #[test]
    fn test_pairing_code_survives_the_qr_text() {
        for kind in [PairingKind::SetupCode, PairingKind::Invite] {
            let code = PairingCode {
                kind,
                fingerprint: [7; 32],
                code: Secret::from([9; 32]),
            };
            assert_eq!(PairingCode::from_text(&code.to_text()), Some(code));
        }
        for wrong in ["", "SL1S", "SL2SAAAA", "SL1SAAAA", "SL1S!!!"] {
            assert_eq!(PairingCode::from_text(wrong), None);
        }
    }

    #[test]
    fn test_secrets_are_not_printed() {
        assert_eq!(alloc::format!("{:?}", Secret::from([9; 32])), "Secret");
    }
}
