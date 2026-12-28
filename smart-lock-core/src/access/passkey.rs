//! Touch ID or Face ID before unlocking, checked by the lock itself.
//!
//! The website asks the browser for a passkey signature over a challenge from
//! the lock. Only a signature that says the person was verified counts.

use alloc::string::String;
use alloc::vec::Vec;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

/// How long a challenge may be answered.
pub const CHALLENGE_LIFETIME_MS: u64 = 30_000;
/// Longest website address that is kept.
pub const MAX_ORIGIN_LEN: usize = 96;

/// The person was present.
const USER_PRESENT: u8 = 0x01;
/// The person was verified, by Touch ID, Face ID or the device's passcode.
const USER_VERIFIED: u8 = 0x04;

/// A phone's passkey, and the website it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passkey {
    /// Compressed P-256 public key.
    pub(super) key: [u8; 33],
    /// SHA-256 of the website's relying party id.
    pub(super) site: [u8; 32],
    /// The website's address, such as `https://lock.example`.
    pub(super) origin: String,
}

impl Passkey {
    /// Take a passkey from the website. `None` if anything in it is unusable.
    pub fn new(public_key: &[u8], relying_party: &str, origin: &str) -> Option<Self> {
        if relying_party.is_empty() || origin.is_empty() || origin.len() > MAX_ORIGIN_LEN {
            return None;
        }
        let key = VerifyingKey::from_sec1_bytes(public_key).ok()?;
        Some(Self {
            key: key.to_encoded_point(true).as_bytes().try_into().ok()?,
            site: Sha256::digest(relying_party).into(),
            origin: origin.into(),
        })
    }
}

/// The browser's answer to a challenge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assertion {
    /// `authenticatorData` from the browser.
    pub authenticator_data: Vec<u8>,
    /// `clientDataJSON` from the browser.
    pub client_data: Vec<u8>,
    /// The signature, in the DER form that browsers use.
    pub signature: Vec<u8>,
}

#[derive(serde::Deserialize)]
struct ClientData<'a> {
    #[serde(rename = "type", borrow)]
    kind: alloc::borrow::Cow<'a, str>,
    #[serde(borrow)]
    challenge: alloc::borrow::Cow<'a, str>,
    #[serde(borrow)]
    origin: alloc::borrow::Cow<'a, str>,
}

/// Whether `assertion` answers `challenge` with `passkey`, from the right
/// website and with the person verified.
#[inline(never)]
pub fn verify(passkey: &Passkey, challenge: &[u8; 32], assertion: &Assertion) -> bool {
    let data = &assertion.authenticator_data;
    let Some((site, rest)) = data.split_at_checked(32) else {
        return false;
    };
    let needed = USER_PRESENT | USER_VERIFIED;
    let verified = rest.first().is_some_and(|flags| flags & needed == needed);
    if site != passkey.site || !verified || rest.len() < 5 {
        return false;
    }

    let Ok(client) = serde_json::from_slice::<ClientData<'_>>(&assertion.client_data) else {
        return false;
    };
    if client.kind != "webauthn.get"
        || client.origin != passkey.origin
        || client.challenge != URL_SAFE_NO_PAD.encode(challenge)
    {
        return false;
    }

    let (Ok(key), Ok(signature)) = (
        VerifyingKey::from_sec1_bytes(&passkey.key),
        Signature::from_der(&assertion.signature),
    ) else {
        return false;
    };
    let signed = [&data[..], &Sha256::digest(&assertion.client_data)].concat();
    key.verify(&signed, &signature).is_ok()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use p256::ecdsa::SigningKey;
    use p256::ecdsa::signature::Signer;

    pub const SITE: &str = "lock.example";
    pub const ORIGIN: &str = "https://lock.example";

    pub fn key() -> SigningKey {
        SigningKey::from_slice(&[3; 32]).unwrap()
    }

    pub fn public_key() -> Vec<u8> {
        key()
            .verifying_key()
            .to_encoded_point(false)
            .as_bytes()
            .to_vec()
    }

    /// What a browser would answer.
    pub fn answer(challenge: &[u8], site: &str, origin: &str, flags: u8) -> Assertion {
        let mut authenticator_data = Sha256::digest(site).to_vec();
        authenticator_data.push(flags);
        authenticator_data.extend_from_slice(&[0, 0, 0, 1]);
        let client_data = format!(
            r#"{{"type":"webauthn.get","challenge":"{}","origin":"{origin}","crossOrigin":false}}"#,
            URL_SAFE_NO_PAD.encode(challenge)
        )
        .into_bytes();
        let signed = [&authenticator_data[..], &Sha256::digest(&client_data)].concat();
        let signature: Signature = key().sign(&signed);
        Assertion {
            authenticator_data,
            client_data,
            signature: signature.to_der().as_bytes().to_vec(),
        }
    }

    fn passkey() -> Passkey {
        Passkey::new(&public_key(), SITE, ORIGIN).unwrap()
    }

    #[test]
    fn test_verified_person_is_accepted() {
        let answer = answer(&[7; 32], SITE, ORIGIN, 0x05);
        assert!(verify(&passkey(), &[7; 32], &answer));
    }

    #[test]
    fn test_presence_without_verification_is_refused() {
        for flags in [0x00, 0x01, 0x04] {
            let answer = answer(&[7; 32], SITE, ORIGIN, flags);
            assert!(!verify(&passkey(), &[7; 32], &answer), "{flags:#x}");
        }
    }

    #[test]
    fn test_other_challenge_or_website_is_refused() {
        for answer in [
            answer(&[8; 32], SITE, ORIGIN, 0x05),
            answer(&[7; 32], "evil.example", ORIGIN, 0x05),
            answer(&[7; 32], SITE, "https://evil.example", 0x05),
        ] {
            assert!(!verify(&passkey(), &[7; 32], &answer));
        }
    }

    #[test]
    fn test_changed_answer_is_refused() {
        let good = answer(&[7; 32], SITE, ORIGIN, 0x05);
        let mut counter = good.clone();
        counter.authenticator_data[36] ^= 1;
        let mut client = good.clone();
        client.client_data.push(b' ');
        let mut signature = good.clone();
        signature.signature[10] ^= 1;
        let mut short = good;
        short.authenticator_data.truncate(20);
        for changed in [counter, client, signature, short] {
            assert!(!verify(&passkey(), &[7; 32], &changed));
        }
    }

    #[test]
    fn test_unusable_passkey_is_refused() {
        assert!(Passkey::new(&[4; 65], SITE, ORIGIN).is_none());
        assert!(Passkey::new(&public_key(), "", ORIGIN).is_none());
        assert!(Passkey::new(&public_key(), SITE, &"x".repeat(97)).is_none());
    }
}
