//! The phone side of the lock's handshake, for the companion website.
//!
//! This only wraps `smart-lock-core`, so the website runs the code that the
//! lock is tested with. The signing keys never come here: the browser keeps
//! them and signs what [`Session::read_reply`] returns.

#[cfg(feature = "simulator")]
mod simulator;

use rand_core::OsRng;
use smart_lock_core::access::crypto::{LockPublicKeys, PairingCode, PairingKind, PhoneKeys};
use smart_lock_core::access::handshake::{
    Channel, Entry, NewPhone, PhoneHandshake, PhoneSession, Platform,
};
use smart_lock_core::access::message::{Assembler, Kind, pieces};
use smart_lock_core::ble;
use smart_lock_core::permission::PhoneId;
use wasm_bindgen::prelude::*;

#[cfg(feature = "simulator")]
pub use simulator::{SimulatedLink, SimulatedLock};

/// Longest message to accept from the lock.
const MAX_FROM_LOCK: usize = 16_384;

/// The Bluetooth service, then the characteristics to and from the lock.
#[wasm_bindgen]
pub fn bluetooth_ids() -> Vec<String> {
    [ble::SERVICE_UUID, ble::TO_LOCK_UUID, ble::FROM_LOCK_UUID]
        .into_iter()
        .map(uuid_text)
        .collect()
}

/// A UUID in the form that browsers take.
fn uuid_text(uuid: u128) -> String {
    let hex = format!("{uuid:032x}");
    [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ]
    .join("-")
}

/// Whether a scanned text is a code for a lock: `setup`, `invite` or nothing.
#[wasm_bindgen]
pub fn code_kind(text: &str) -> Option<String> {
    PairingCode::from_text(text).map(|code| {
        match code.kind {
            PairingKind::SetupCode => "setup",
            PairingKind::Invite => "invite",
        }
        .into()
    })
}

/// The id that the lock gives a phone with these public keys.
#[wasm_bindgen]
pub fn phone_id(keys: &[u8]) -> Option<Vec<u8>> {
    PhoneKeys::from_bytes(keys).map(|keys| keys.id().0.to_vec())
}

enum State {
    /// The hello is made and the lock's reply is awaited.
    Waiting(Box<PhoneHandshake<OsRng>>),
    /// The lock has proved itself, and waits for the phone's signatures.
    Proving(PhoneSession),
    Open(Channel),
    /// Something failed. The connection must end.
    Failed,
}

/// One encrypted session with the lock.
///
/// Every function returns nothing when it fails, and the session is then over.
#[wasm_bindgen]
pub struct Session {
    state: State,
    kind: Kind,
    hello: Vec<u8>,
}

impl Session {
    fn start(
        lock: &LockPublicKeys,
        entry: Entry,
        phone: Option<PhoneId>,
        secret: [u8; 32],
    ) -> Option<Self> {
        let (hello, waiting) = PhoneHandshake::<OsRng>::start(lock, entry, phone, &secret.into())?;
        Some(Self {
            state: State::Waiting(Box::new(waiting)),
            kind: entry.hello_kind(),
            hello,
        })
    }

    fn take(&mut self) -> State {
        core::mem::replace(&mut self.state, State::Failed)
    }
}

#[wasm_bindgen]
impl Session {
    /// Start as an enrolled phone.
    pub fn enrolled(lock_keys: &[u8], phone_id: &[u8], secret: &[u8]) -> Option<Session> {
        Self::start(
            &LockPublicKeys::from_bytes(lock_keys)?,
            Entry::Enrolled,
            Some(PhoneId(phone_id.try_into().ok()?)),
            secret.try_into().ok()?,
        )
    }

    /// Start pairing. Nothing if the keys don't belong to the lock that the
    /// code was made for.
    pub fn pairing(lock_keys: &[u8], code: &str) -> Option<Session> {
        let lock = LockPublicKeys::from_bytes(lock_keys)?;
        let code = PairingCode::from_text(code)?;
        if lock.fingerprint() != code.fingerprint {
            return None;
        }
        Self::start(
            &lock,
            Entry::Pairing(code.kind),
            None,
            *code.code.as_bytes(),
        )
    }

    /// The kind of message to send [`hello`](Self::hello) as.
    pub fn hello_kind(&self) -> u8 {
        self.kind as u8
    }

    /// The first message to send.
    pub fn hello(&self) -> Vec<u8> {
        self.hello.clone()
    }

    /// Check the lock's reply. Returns the text to sign with both keys, or
    /// nothing if this isn't the real lock or the secrets differ.
    pub fn read_reply(&mut self, reply: &[u8]) -> Option<Vec<u8>> {
        let State::Waiting(waiting) = self.take() else {
            return None;
        };
        let session = waiting.read_reply(reply)?;
        let text = session.text_to_sign();
        self.state = State::Proving(session);
        Some(text)
    }

    /// Finish as an enrolled phone. Returns the message to send.
    pub fn prove(&mut self, signatures: &[u8]) -> Option<Vec<u8>> {
        let State::Proving(session) = self.take() else {
            return None;
        };
        let (message, channel) = session.prove(signatures)?;
        self.state = State::Open(channel);
        Some(message)
    }

    /// Finish pairing. Returns the message to send.
    pub fn enroll(
        &mut self,
        keys: &[u8],
        signatures: &[u8],
        name: &str,
        platform: u8,
    ) -> Option<Vec<u8>> {
        let State::Proving(session) = self.take() else {
            return None;
        };
        let phone = NewPhone {
            keys: PhoneKeys::from_bytes(keys)?,
            name: name.into(),
            platform: Platform::from_byte(platform),
        };
        let (message, channel) = session.enroll(&phone, signatures)?;
        self.state = State::Open(channel);
        Some(message)
    }

    /// Encrypt a message.
    pub fn seal(&mut self, message: &[u8]) -> Option<Vec<u8>> {
        match &mut self.state {
            State::Open(channel) => channel.seal(message),
            State::Waiting(_) | State::Proving(_) | State::Failed => None,
        }
    }

    /// Decrypt a message.
    pub fn open(&mut self, sealed: &[u8]) -> Option<Vec<u8>> {
        let State::Open(mut channel) = self.take() else {
            return None;
        };
        let message = channel.open(sealed)?;
        self.state = State::Open(channel);
        Some(message)
    }
}

/// Split a message into pieces of at most `piece_len` bytes. Nothing if there
/// is no such kind.
#[wasm_bindgen]
pub fn split(kind: u8, message: &[u8], piece_len: usize) -> Option<Vec<Piece>> {
    let kind = kind_from(kind)?;
    Some(pieces(kind, message, piece_len).map(Piece).collect())
}

fn kind_from(byte: u8) -> Option<Kind> {
    [
        Kind::GetKeys,
        Kind::Keys,
        Kind::Hello,
        Kind::HelloSetup,
        Kind::HelloInvite,
        Kind::Reply,
        Kind::Sealed,
    ]
    .into_iter()
    .find(|kind| *kind as u8 == byte)
}

/// A piece of a message, ready to send.
#[wasm_bindgen]
pub struct Piece(Vec<u8>);

#[wasm_bindgen]
impl Piece {
    /// Its bytes.
    pub fn bytes(&self) -> Vec<u8> {
        self.0.clone()
    }
}

/// A whole message from the lock.
#[wasm_bindgen]
pub struct Message {
    kind: Kind,
    data: Vec<u8>,
}

#[wasm_bindgen]
impl Message {
    /// Its kind.
    pub fn kind(&self) -> u8 {
        self.kind as u8
    }

    /// Its contents.
    pub fn data(&self) -> Vec<u8> {
        self.data.clone()
    }
}

/// Puts pieces from the lock back together.
#[wasm_bindgen]
#[derive(Default)]
pub struct Joiner(Assembler);

#[wasm_bindgen]
impl Joiner {
    /// An empty joiner.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a piece. Returns the message when it is complete.
    ///
    /// # Errors
    ///
    /// If the piece doesn't fit. The connection must end then.
    pub fn push(&mut self, piece: &[u8]) -> Result<Option<Message>, JsError> {
        self.0
            .push(piece, |_| Some(MAX_FROM_LOCK))
            .map(|message| message.map(|(kind, data)| Message { kind, data }))
            .map_err(|_| JsError::new("broken piece"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ids_have_the_form_browsers_take() {
        assert_eq!(
            bluetooth_ids(),
            [
                "4db54a1d-8b4d-4962-9026-9c064f60ffd4",
                "c275b3a7-4aeb-4042-8393-bf288f73925f",
                "ee8d4c6f-1c23-4e72-a829-d77853079987",
            ]
        );
    }

    #[test]
    fn test_a_session_only_moves_forward() {
        let keys = [7; smart_lock_core::access::crypto::LOCK_PUBLIC_LEN];
        // Not usable ML-KEM keys, or usable ones: either way nothing is sealed.
        if let Some(mut session) = Session::enrolled(&keys, &[1; 8], &[2; 32]) {
            assert!(session.seal(b"early").is_none());
            assert!(session.prove(&[0; 10]).is_none());
            assert!(session.read_reply(&[0; 10]).is_none());
        }
        assert!(Session::enrolled(&keys[1..], &[1; 8], &[2; 32]).is_none());
        assert!(Session::enrolled(&keys, &[1; 7], &[2; 32]).is_none());
    }

    #[test]
    fn test_other_texts_are_not_codes() {
        for text in ["", "SL1S", "https://example.com", "SL1Xabc"] {
            assert_eq!(code_kind(text), None);
        }
        let code = format!("SL1I{}", "A".repeat(86));
        assert_eq!(code_kind(&code).as_deref(), Some("invite"));
    }
}
