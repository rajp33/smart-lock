//! One Bluetooth connection, seen from the lock.
//!
//! The firmware feeds in messages and carries out the [`Action`] it gets back.
//! Slow calculations come back as a [`Job`] to run on another thread, so the
//! button and the motor keep working meanwhile.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

use clatter::traits::Rng;
use rand_core::CryptoRngCore;
use subtle::ConstantTimeEq;

use super::crypto::{LOCK_PUBLIC_LEN, LockKeys, PairingKind, PhoneKeys, Secret};
use super::handshake::{
    Channel, Entry, MAX_ENROLL_LEN, NewPhone, PROOF_LEN, Pending, Secrets, TAG_LEN, answer_hello,
    check_enrollment, check_proof,
};
use super::message::Kind;
use super::passkey::{self, Assertion, CHALLENGE_LIFETIME_MS, Passkey};
use super::phones::{Access, Refusal, Role};
use super::request::{Bytes, ErrorCode, MAX_REQUEST_LEN, PhoneInfo, Reply, Request};
use super::storage::RecordStore;
use crate::controller::{Accepted, LockReport};
use crate::permission::{self, DenyReason, PhoneId, Requester};

/// Time to be accepted after connecting.
pub const HANDSHAKE_LIMIT_MS: u64 = 10_000;
/// Time an accepted phone may stay silent.
pub const IDLE_LIMIT_MS: u64 = 60_000;
/// The answer to a pairing phone if there is no room for it. If there is, the
/// answer is its 32-byte phone secret and its role.
pub const LIST_FULL: u8 = 1;
const TOKEN_LEN: usize = 16;

/// What the firmware must do next.
pub enum Action {
    /// Send this message.
    Send(Kind, Vec<u8>),
    /// Run this on the calculation thread, then call [`Session::finish`].
    /// Don't pass on more messages from this phone until then.
    Calculate(Job),
    /// Call [`Session::status`] and send the result.
    SendStatus,
    /// Ask the lock controller, then call [`Session::moved`].
    Move(permission::Request),
    /// Call [`Session::seal`] with [`Reply::Logs`].
    SendLogs,
    /// Disconnect, without telling the phone why.
    Close,
}

/// A slow calculation. Needs about 45 KB of stack.
pub struct Job(Box<Work>);

enum Work {
    Hello {
        keys: Arc<LockKeys>,
        secrets: Secrets,
        hello: Vec<u8>,
    },
    Proof {
        pending: Pending,
        sealed: Vec<u8>,
        keys: PhoneKeys,
    },
    Enrollment {
        pending: Pending,
        sealed: Vec<u8>,
    },
    MakeKeys,
    Check {
        passkey: Passkey,
        challenge: [u8; 32],
        assertion: Assertion,
    },
}

/// The outcome of a [`Job`].
pub struct Done(Outcome);

enum Outcome {
    Hello(Option<(Vec<u8>, Pending)>),
    Proof(Option<Channel>),
    Enrollment(Option<(Channel, NewPhone)>),
    MakeKeys(Option<LockKeys>),
    Check(bool),
}

impl Done {
    /// The result of [`Job::make_keys`].
    pub fn into_keys(self) -> Option<LockKeys> {
        match self.0 {
            Outcome::MakeKeys(keys) => keys,
            Outcome::Hello(_) | Outcome::Proof(_) | Outcome::Enrollment(_) | Outcome::Check(_) => {
                None
            }
        }
    }
}

impl Job {
    fn new(work: Work) -> Self {
        Self(Box::new(work))
    }

    /// Make the lock's own keys, at its first start.
    pub fn make_keys() -> Self {
        Self::new(Work::MakeKeys)
    }

    /// Do the work.
    pub fn run<R: Rng>(self) -> Done {
        Done(match *self.0 {
            Work::Hello {
                keys,
                secrets,
                hello,
            } => Outcome::Hello(answer_hello::<R>(&keys, &secrets, &hello)),
            Work::Proof {
                pending,
                sealed,
                keys,
            } => Outcome::Proof(check_proof(pending, &sealed, &keys)),
            Work::Enrollment { pending, sealed } => {
                Outcome::Enrollment(check_enrollment(pending, &sealed))
            }
            Work::MakeKeys => Outcome::MakeKeys(LockKeys::generate(&mut R::default())),
            Work::Check {
                passkey,
                challenge,
                assertion,
            } => Outcome::Check(passkey::verify(&passkey, &challenge, &assertion)),
        })
    }
}

/// The code a pairing phone used, to compare again when it is enrolled.
type UsedCode = (PairingKind, Secret);

enum State {
    /// Nothing proved yet.
    New,
    /// The reply is being calculated.
    Answering(Option<UsedCode>),
    /// The lock has replied and waits for the proof.
    WaitingForProof(Pending, Option<UsedCode>),
    /// The proof is being checked.
    CheckingProof(PhoneId),
    CheckingEnrollment(UsedCode),
    /// An enrolled phone.
    Open(Open),
    /// Must disconnect.
    Closed,
}

struct Open {
    phone: PhoneId,
    channel: Channel,
    token: Option<([u8; TOKEN_LEN], u64)>,
    challenge: Option<([u8; 32], u64)>,
    /// Waits for Touch ID or Face ID to be checked.
    checking: Option<Request>,
}

/// One connection.
pub struct Session {
    state: State,
    started_ms: u64,
    last_message_ms: u64,
}

impl Session {
    /// A phone has connected.
    pub const fn new(now_ms: u64) -> Self {
        Self {
            state: State::New,
            started_ms: now_ms,
            last_message_ms: now_ms,
        }
    }

    /// The phone, once it is accepted.
    pub const fn phone(&self) -> Option<PhoneId> {
        match &self.state {
            State::Open(open) => Some(open.phone),
            State::New
            | State::Answering(_)
            | State::WaitingForProof(..)
            | State::CheckingProof(_)
            | State::CheckingEnrollment(_)
            | State::Closed => None,
        }
    }

    /// The longest message of a kind that is allowed now. `None` if that kind
    /// isn't. For [`Assembler::push`](super::message::Assembler::push).
    pub const fn limit(&self, kind: Kind) -> Option<usize> {
        match (&self.state, kind) {
            (State::New, Kind::GetKeys) => Some(0),
            (State::New, Kind::Hello) => Some(Entry::Enrolled.hello_len()),
            (State::New, Kind::HelloSetup | Kind::HelloInvite) => {
                Some(Entry::Pairing(PairingKind::SetupCode).hello_len())
            }
            (State::WaitingForProof(_, None), Kind::Sealed) => Some(PROOF_LEN),
            (State::WaitingForProof(_, Some(_)), Kind::Sealed) => Some(MAX_ENROLL_LEN),
            (State::Open(_), Kind::Sealed) => Some(MAX_REQUEST_LEN + TAG_LEN),
            _ => None,
        }
    }

    /// Whether the connection must end now: too slow, idle, removed or refused.
    ///
    /// Ask this at least once a second, after sending a message, and before
    /// passing on a request to move.
    pub fn must_close<S: RecordStore>(&self, access: &Access<S>, now_ms: u64) -> bool {
        match &self.state {
            State::Closed => true,
            State::Open(open) => {
                now_ms.saturating_sub(self.last_message_ms) >= IDLE_LIMIT_MS
                    || access.phone(open.phone).is_none()
            }
            State::New
            | State::Answering(_)
            | State::WaitingForProof(..)
            | State::CheckingProof(_)
            | State::CheckingEnrollment(_) => {
                now_ms.saturating_sub(self.started_ms) >= HANDSHAKE_LIMIT_MS
            }
        }
    }

    /// A complete message has arrived.
    pub fn message<S: RecordStore>(
        &mut self,
        kind: Kind,
        message: Vec<u8>,
        access: &mut Access<S>,
        now_ms: u64,
        rng: &mut impl CryptoRngCore,
    ) -> Action {
        let allowed = self.limit(kind).is_some_and(|limit| message.len() <= limit);
        if !allowed || self.must_close(access, now_ms) {
            return self.close();
        }
        self.last_message_ms = now_ms;

        match core::mem::replace(&mut self.state, State::Closed) {
            State::New => self.first_message(kind, message, access, now_ms),
            State::WaitingForProof(pending, used) => self.proof(pending, used, message, access),
            State::Open(mut open) => {
                let Some(json) = open.channel.open(&message) else {
                    return Action::Close;
                };
                let action = open.request(&json, access, now_ms, rng);
                self.state = State::Open(open);
                self.unless_closing(action)
            }
            State::Answering(_)
            | State::CheckingProof(_)
            | State::CheckingEnrollment(_)
            | State::Closed => Action::Close,
        }
    }

    fn first_message<S: RecordStore>(
        &mut self,
        kind: Kind,
        message: Vec<u8>,
        access: &Access<S>,
        now_ms: u64,
    ) -> Action {
        let entry = match kind {
            Kind::GetKeys if access.pairing_open(now_ms) => {
                self.state = State::New;
                let keys = access.keys().public().as_bytes().to_vec();
                debug_assert_eq!(keys.len(), LOCK_PUBLIC_LEN);
                return Action::Send(Kind::Keys, keys);
            }
            Kind::Hello => Entry::Enrolled,
            Kind::HelloSetup => Entry::Pairing(PairingKind::SetupCode),
            Kind::HelloInvite => Entry::Pairing(PairingKind::Invite),
            Kind::GetKeys | Kind::Keys | Kind::Reply | Kind::Sealed => return Action::Close,
        };
        let Some(secrets) = access.secrets(entry, now_ms) else {
            return Action::Close;
        };
        let used = match &secrets {
            Secrets::Phones(_) => None,
            Secrets::Pairing(kind, code) => Some((*kind, code.clone())),
        };
        self.state = State::Answering(used);
        Action::Calculate(Job::new(Work::Hello {
            keys: access.keys(),
            secrets,
            hello: message,
        }))
    }

    fn proof<S: RecordStore>(
        &mut self,
        pending: Pending,
        used: Option<UsedCode>,
        sealed: Vec<u8>,
        access: &mut Access<S>,
    ) -> Action {
        match (used, pending.claimed_phone()) {
            (Some(used), None) => {
                self.state = State::CheckingEnrollment(used);
                Action::Calculate(Job::new(Work::Enrollment { pending, sealed }))
            }
            (None, Some(phone)) => {
                let Some(keys) = access.phone_keys(phone) else {
                    return Action::Close;
                };
                self.state = State::CheckingProof(phone);
                Action::Calculate(Job::new(Work::Proof {
                    pending,
                    sealed,
                    keys,
                }))
            }
            _ => Action::Close,
        }
    }

    /// A [`Job`] of this session is done.
    pub fn finish<S: RecordStore>(
        &mut self,
        done: Done,
        access: &mut Access<S>,
        now_ms: u64,
        rng: &mut impl CryptoRngCore,
    ) -> Action {
        // Anything could have changed while the calculation ran.
        if self.must_close(access, now_ms) {
            return self.close();
        }
        match (core::mem::replace(&mut self.state, State::Closed), done.0) {
            (State::Answering(used), Outcome::Hello(Some((reply, pending)))) => {
                self.state = State::WaitingForProof(pending, used);
                Action::Send(Kind::Reply, reply)
            }
            (State::CheckingProof(phone), Outcome::Proof(Some(channel))) => {
                if access.phone(phone).is_none() {
                    return Action::Close;
                }
                self.accept(phone, channel, now_ms);
                Action::SendStatus
            }
            (
                State::CheckingEnrollment((kind, code)),
                Outcome::Enrollment(Some((channel, new))),
            ) => {
                let phone = new.keys.id();
                let (secret, role) = match access.enroll(kind, &code, new, now_ms, rng) {
                    Ok(enrolled) => enrolled,
                    // The phone knew the code, so it may know this.
                    Err(Refusal::Full) => {
                        let mut channel = channel;
                        return match channel.seal(&[LIST_FULL]) {
                            Some(sealed) => Action::Send(Kind::Sealed, sealed),
                            None => Action::Close,
                        };
                    }
                    Err(_) => return Action::Close,
                };
                self.accept(phone, channel, now_ms);
                let mut message = Vec::with_capacity(33);
                message.extend_from_slice(secret.as_bytes());
                message.push(role as u8);
                self.send_sealed(&message)
            }
            (State::Open(mut open), Outcome::Check(passed)) => {
                let action = match open.checking.take() {
                    Some(request) if passed => open.execute(request, access, now_ms, rng),
                    Some(_) => open.refuse(ErrorCode::CheckFailed),
                    None => Action::Close,
                };
                self.state = State::Open(open);
                self.unless_closing(action)
            }
            _ => Action::Close,
        }
    }

    fn accept(&mut self, phone: PhoneId, channel: Channel, now_ms: u64) {
        self.last_message_ms = now_ms;
        self.state = State::Open(Open {
            phone,
            channel,
            token: None,
            challenge: None,
            checking: None,
        });
    }

    /// The status, sealed for this phone. `None` if it isn't accepted.
    ///
    /// Owners hear once about phones that were added with the setup code.
    pub fn status<S: RecordStore>(
        &mut self,
        lock: LockReport,
        access: &mut Access<S>,
        rng: &mut impl CryptoRngCore,
    ) -> Option<Vec<u8>> {
        let id = self.phone()?;
        let phone = access.phone(id)?;
        let reply = Reply::Status {
            lock: lock.status,
            jammed: lock.jammed,
            measured: lock.measured,
            role: phone.role,
            passkey: phone.passkey.is_some(),
            keys_protected: access.is_protected(),
            new_phones: match phone.role {
                Role::Owner => access
                    .news_for(id)
                    .into_iter()
                    .map(PhoneInfo::from)
                    .collect(),
                Role::Member => Vec::new(),
            },
        };
        let sealed = self.seal(&reply)?;
        if matches!(&reply, Reply::Status { new_phones, .. } if !new_phones.is_empty()) {
            // If this can't be saved, the owner simply hears it again.
            let _ = access.told(id, rng);
        }
        Some(sealed)
    }

    /// The controller's answer to an [`Action::Move`], sealed for this phone.
    pub fn moved(&mut self, result: Result<Accepted, DenyReason>) -> Option<Vec<u8>> {
        self.seal(&match result {
            Ok(Accepted::Move(_) | Accepted::AlreadyMoving | Accepted::AlreadyThere) => Reply::Ok,
            Err(reason) => Reply::Error {
                code: reason.into(),
            },
        })
    }

    /// Seal an answer for this phone. `None` if it isn't accepted.
    pub fn seal(&mut self, reply: &Reply) -> Option<Vec<u8>> {
        match &mut self.state {
            State::Open(open) => open.channel.seal(&reply.to_json()),
            State::New
            | State::Answering(_)
            | State::WaitingForProof(..)
            | State::CheckingProof(_)
            | State::CheckingEnrollment(_)
            | State::Closed => None,
        }
    }

    fn send_sealed(&mut self, message: &[u8]) -> Action {
        let sealed = match &mut self.state {
            State::Open(open) => open.channel.seal(message),
            _ => None,
        };
        match sealed {
            Some(sealed) => Action::Send(Kind::Sealed, sealed),
            None => self.close(),
        }
    }

    fn close(&mut self) -> Action {
        self.state = State::Closed;
        Action::Close
    }

    fn unless_closing(&mut self, action: Action) -> Action {
        if matches!(action, Action::Close) {
            self.state = State::Closed;
        }
        action
    }
}

impl Open {
    fn request<S: RecordStore>(
        &mut self,
        json: &[u8],
        access: &mut Access<S>,
        now_ms: u64,
        rng: &mut impl CryptoRngCore,
    ) -> Action {
        let Some(mut request) = Request::from_json(json) else {
            return self.refuse(ErrorCode::Invalid);
        };
        let Some(phone) = access.phone(self.phone) else {
            return Action::Close;
        };
        if request.needed_role() == Role::Owner && phone.role != Role::Owner {
            return self.refuse(ErrorCode::OwnersOnly);
        }

        let (passkey, check) = match (&request, &phone.passkey) {
            (Request::SetPasskey { .. }, Some(_)) => return self.refuse(ErrorCode::Refused),
            (
                Request::SetPasskey {
                    key,
                    site,
                    origin,
                    check,
                },
                None,
            ) => match Passkey::new(&key.0, site, origin) {
                Some(new) => (new, check.clone()),
                None => return self.refuse(ErrorCode::Invalid),
            },
            (_, Some(passkey)) => {
                let passkey = passkey.clone();
                match request.take_check() {
                    Some(Some(check)) => (passkey, check),
                    Some(None) => return self.refuse(ErrorCode::CheckNeeded),
                    None => return self.execute(request, access, now_ms, rng),
                }
            }
            (_, None) => return self.execute(request, access, now_ms, rng),
        };

        // A challenge is good for one try.
        let challenge = match self.challenge.take() {
            Some((challenge, issued)) if now_ms.saturating_sub(issued) <= CHALLENGE_LIFETIME_MS => {
                challenge
            }
            Some(_) | None => return self.refuse(ErrorCode::CheckFailed),
        };
        self.checking = Some(request);
        Action::Calculate(Job::new(Work::Check {
            passkey,
            challenge,
            assertion: check.into(),
        }))
    }

    /// Carry out a request that is allowed.
    fn execute<S: RecordStore>(
        &mut self,
        request: Request,
        access: &mut Access<S>,
        now_ms: u64,
        rng: &mut impl CryptoRngCore,
    ) -> Action {
        let result = match request {
            Request::GetStatus => return Action::SendStatus,
            Request::GetLogs => return Action::SendLogs,
            Request::Lock => return self.ask_to_move(permission::Action::Lock, now_ms),
            Request::Unlock { token } => {
                // Used up, whether it is right or not.
                return match self.token.take() {
                    Some((expected, issued_ms)) if token.0.ct_eq(&expected).into() => {
                        self.ask_to_move(permission::Action::Unlock, issued_ms)
                    }
                    Some(_) | None => self.refuse(ErrorCode::BadToken),
                };
            }
            Request::Token { .. } => {
                let mut token = [0; TOKEN_LEN];
                rng.fill_bytes(&mut token);
                self.token = Some((token, now_ms));
                Ok(Reply::Token {
                    token: Bytes(token.to_vec()),
                })
            }
            Request::Challenge => {
                let mut challenge = [0; 32];
                rng.fill_bytes(&mut challenge);
                self.challenge = Some((challenge, now_ms));
                Ok(Reply::Challenge {
                    challenge: Bytes(challenge.to_vec()),
                })
            }
            Request::SetPasskey {
                key, site, origin, ..
            } => match Passkey::new(&key.0, &site, &origin) {
                Some(passkey) => access
                    .set_passkey(self.phone, Some(passkey), rng)
                    .map(|()| Reply::Ok)
                    .map_err(ErrorCode::from),
                None => Err(ErrorCode::Invalid),
            },
            Request::ClearPasskey { .. } => access
                .set_passkey(self.phone, None, rng)
                .map(|()| Reply::Ok)
                .map_err(ErrorCode::from),
            Request::Phones => Ok(Reply::Phones {
                phones: access.phones().map(PhoneInfo::from).collect(),
            }),
            Request::Invite { role, .. } => access
                .invite(role, now_ms, rng)
                .map(|code| Reply::Code {
                    code: code.to_text(),
                })
                .map_err(ErrorCode::from),
            Request::Rename { id, name } => match id.phone_id() {
                Some(id) => access
                    .rename(id, &name, rng)
                    .map(|()| Reply::Ok)
                    .map_err(ErrorCode::from),
                None => Err(ErrorCode::NotFound),
            },
            Request::Remove { id, .. } => match id.phone_id() {
                Some(id) => access
                    .remove(id)
                    .map(|()| Reply::Ok)
                    .map_err(ErrorCode::from),
                None => Err(ErrorCode::NotFound),
            },
            Request::NewSetupCode { .. } => access
                .replace_setup_code(rng)
                .map(|code| Reply::Code {
                    code: code.to_text(),
                })
                .map_err(ErrorCode::from),
        };
        self.send(&result.unwrap_or_else(|code| Reply::Error { code }))
    }

    /// The controller decides, with the shared permission check.
    fn ask_to_move(&self, action: permission::Action, started_ms: u64) -> Action {
        Action::Move(permission::Request {
            requester: Requester::Phone(self.phone),
            action,
            started_ms,
        })
    }

    fn refuse(&mut self, code: ErrorCode) -> Action {
        self.send(&Reply::Error { code })
    }

    fn send(&mut self, reply: &Reply) -> Action {
        match self.channel.seal(&reply.to_json()) {
            Some(sealed) => Action::Send(Kind::Sealed, sealed),
            None => Action::Close,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::crypto::{LockPublicKeys, PairingCode};
    use crate::access::handshake::PhoneHandshake;
    use crate::access::passkey::tests as passkeys;
    use crate::access::phones::MAX_PHONES;
    use crate::access::storage::StorageKey;
    use crate::access::testing::{self, TestPhone, TestRng, TestStore};
    use crate::permission::{Action as Move, Enrollment, MAX_REQUEST_AGE_MS};
    use proptest::prelude::*;
    use serde_json::{Value, json};

    type Lock = Access<TestStore>;

    fn lock() -> Lock {
        testing::load(
            TestStore::default(),
            StorageKey::DEVELOPMENT,
            &mut TestRng::default(),
        )
        .unwrap()
    }

    /// Both ends of an accepted connection.
    struct Link {
        session: Session,
        phone: Channel,
    }

    fn sent(action: Action) -> Option<(Kind, Vec<u8>)> {
        match action {
            Action::Send(kind, message) => Some((kind, message)),
            _ => None,
        }
    }

    /// Pass a message to the lock and run the calculation it leads to.
    fn step(
        session: &mut Session,
        lock: &mut Lock,
        kind: Kind,
        message: &[u8],
        now: u64,
    ) -> Action {
        let rng = &mut TestRng::default();
        match session.message(kind, message.to_vec(), lock, now, rng) {
            Action::Calculate(job) => {
                assert!(session.limit(Kind::Sealed).is_none() || session.phone().is_some());
                session.finish(job.run::<TestRng>(), lock, now, rng)
            }
            other => other,
        }
    }

    /// Pair a phone. Returns its connection, or the lock's one-byte refusal.
    fn pair(
        lock: &mut Lock,
        phone: &mut TestPhone,
        code: &PairingCode,
        now: u64,
    ) -> Result<(Link, Role), Option<u8>> {
        let mut session = Session::new(now);
        let (kind, keys) = sent(step(&mut session, lock, Kind::GetKeys, &[], now)).ok_or(None)?;
        assert_eq!(kind, Kind::Keys);
        let keys = LockPublicKeys::from_bytes(&keys).unwrap();
        assert_eq!(keys.fingerprint(), code.fingerprint);
        let entry = Entry::Pairing(code.kind);
        let (hello, waiting) =
            PhoneHandshake::<TestRng>::start(&keys, entry, None, &code.code).unwrap();
        let (_, reply) =
            sent(step(&mut session, lock, entry.hello_kind(), &hello, now)).ok_or(None)?;
        let ready = waiting.read_reply(&reply).ok_or(None)?;
        let signatures = phone.sign(&ready.text_to_sign());
        let (message, mut channel) = ready
            .enroll(&phone.new_phone("Phone"), &signatures)
            .unwrap();
        let (_, sealed) =
            sent(step(&mut session, lock, Kind::Sealed, &message, now)).ok_or(None)?;
        let answer = channel.open(&sealed).unwrap();
        if answer.len() == 1 {
            assert!(session.must_close(lock, now));
            return Err(Some(answer[0]));
        }
        phone.set_secret(Secret::from(<[u8; 32]>::try_from(&answer[..32]).unwrap()));
        let role = lock.phone(phone.id()).unwrap().role;
        assert_eq!(answer[32], role as u8);
        Ok((
            Link {
                session,
                phone: channel,
            },
            role,
        ))
    }

    fn pair_owner(lock: &mut Lock, number: u8, now: u64) -> (TestPhone, Link) {
        let mut phone = TestPhone::new(number);
        lock.open_window(now);
        let code = lock.setup_code();
        let Ok((link, Role::Owner)) = pair(lock, &mut phone, &code, now) else {
            panic!("not paired")
        };
        (phone, link)
    }

    fn connect(lock: &mut Lock, phone: &TestPhone, now: u64) -> Option<Link> {
        let mut session = Session::new(now);
        let (hello, waiting) = PhoneHandshake::<TestRng>::start(
            &lock.keys().public(),
            Entry::Enrolled,
            Some(phone.id()),
            &phone.secret(),
        )?;
        let (_, reply) = sent(step(&mut session, lock, Kind::Hello, &hello, now))?;
        let ready = waiting.read_reply(&reply)?;
        let signatures = phone.sign(&ready.text_to_sign());
        let (proof, channel) = ready.prove(&signatures)?;
        match step(&mut session, lock, Kind::Sealed, &proof, now) {
            Action::SendStatus => Some(Link {
                session,
                phone: channel,
            }),
            _ => None,
        }
    }

    impl Link {
        fn send(&mut self, lock: &mut Lock, request: Value, now: u64) -> Action {
            let sealed = self.phone.seal(request.to_string().as_bytes()).unwrap();
            step(&mut self.session, lock, Kind::Sealed, &sealed, now)
        }

        fn read(&mut self, sealed: &[u8]) -> Value {
            serde_json::from_slice(&self.phone.open(sealed).unwrap()).unwrap()
        }

        /// Send a request that gets an answer straight away.
        fn ask(&mut self, lock: &mut Lock, request: Value, now: u64) -> Value {
            let (_, sealed) = sent(self.send(lock, request, now)).expect("no answer");
            self.read(&sealed)
        }

        fn status(&mut self, lock: &mut Lock) -> Value {
            let report = LockReport {
                status: crate::LockStatus::Locked,
                jammed: false,
                measured: true,
            };
            let sealed = self
                .session
                .status(report, lock, &mut TestRng::default())
                .unwrap();
            self.read(&sealed)
        }

        fn token(&mut self, lock: &mut Lock, now: u64) -> Value {
            self.ask(lock, json!({"cmd": "Token"}), now)["token"].clone()
        }

        /// An answer to a fresh challenge.
        fn check(&mut self, lock: &mut Lock, flags: u8, now: u64) -> Value {
            let answer = self.ask(lock, json!({"cmd": "Challenge"}), now);
            let challenge: Bytes = serde_json::from_value(answer["challenge"].clone()).unwrap();
            let answer = passkeys::answer(&challenge.0, passkeys::SITE, passkeys::ORIGIN, flags);
            json!({
                "auth": Bytes(answer.authenticator_data),
                "client": Bytes(answer.client_data),
                "sig": Bytes(answer.signature),
            })
        }

        fn turn_passkey_on(&mut self, lock: &mut Lock, now: u64) {
            let check = self.check(lock, 5, now);
            let answer = self.ask(lock, set_passkey(check), now);
            assert_eq!(answer, json!({"result": "ok"}));
        }
    }

    fn set_passkey(check: Value) -> Value {
        json!({
            "cmd": "SetPasskey",
            "key": Bytes(passkeys::public_key()),
            "site": passkeys::SITE,
            "origin": passkeys::ORIGIN,
            "check": check,
        })
    }

    fn error(code: &str) -> Value {
        json!({"result": "error", "code": code})
    }

    #[test]
    fn test_paired_phone_connects_again_and_sees_the_status() {
        let mut lock = lock();
        let (phone, _) = pair_owner(&mut lock, 1, 0);
        let mut link = connect(&mut lock, &phone, 70_000).unwrap();
        assert_eq!(link.session.phone(), Some(phone.id()));
        assert_eq!(
            link.status(&mut lock),
            json!({
                "result": "status", "lock": "locked", "jammed": false,
                "measured": true, "role": "owner",
                "passkey": false, "keys_protected": false,
            })
        );
    }

    #[test]
    fn test_unknown_phone_is_disconnected() {
        let mut lock = lock();
        pair_owner(&mut lock, 1, 0);
        assert!(connect(&mut lock, &TestPhone::new(2), 0).is_none());
    }

    #[test]
    fn test_one_wrong_signature_is_refused() {
        let mut lock = lock();
        let (phone, _) = pair_owner(&mut lock, 1, 0);
        for damaged in [10, 3_309 + 10] {
            let mut session = Session::new(0);
            let (hello, waiting) = PhoneHandshake::<TestRng>::start(
                &lock.keys().public(),
                Entry::Enrolled,
                Some(phone.id()),
                &phone.secret(),
            )
            .unwrap();
            let (_, reply) = sent(step(&mut session, &mut lock, Kind::Hello, &hello, 0)).unwrap();
            let ready = waiting.read_reply(&reply).unwrap();
            let mut signatures = phone.sign(&ready.text_to_sign());
            signatures[damaged] ^= 1;
            let (proof, _) = ready.prove(&signatures).unwrap();
            let action = step(&mut session, &mut lock, Kind::Sealed, &proof, 0);
            assert!(matches!(action, Action::Close));
            assert!(session.phone().is_none());
        }
    }

    #[test]
    fn test_command_before_the_handshake_ends_the_connection() {
        let mut lock = lock();
        pair_owner(&mut lock, 1, 0);
        let mut session = Session::new(0);
        assert!(session.limit(Kind::Sealed).is_none());
        let action = step(
            &mut session,
            &mut lock,
            Kind::Sealed,
            br#"{"cmd":"Lock"}"#,
            0,
        );
        assert!(matches!(action, Action::Close));
        assert!(session.must_close(&lock, 0));
    }

    #[test]
    fn test_keys_are_shown_only_while_pairing_is_open() {
        let mut lock = lock();
        let get = |lock: &mut Lock, now| {
            sent(step(&mut Session::new(now), lock, Kind::GetKeys, &[], now)).is_some()
        };
        assert!(!get(&mut lock, 0));
        lock.open_window(0);
        assert!(get(&mut lock, 59_999));
        assert!(!get(&mut lock, 60_000));
    }

    #[test]
    fn test_replayed_request_ends_the_session() {
        let mut lock = lock();
        let (_, mut link) = pair_owner(&mut lock, 1, 0);
        let sealed = link.phone.seal(br#"{"cmd":"Lock"}"#).unwrap();
        let first = step(&mut link.session, &mut lock, Kind::Sealed, &sealed, 0);
        assert!(matches!(first, Action::Move(_)));
        let second = step(&mut link.session, &mut lock, Kind::Sealed, &sealed, 0);
        assert!(matches!(second, Action::Close));
        assert!(link.session.must_close(&lock, 0));
    }

    #[test]
    fn test_setup_code_needs_the_button_and_a_wrong_one_keeps_the_window() {
        let mut lock = lock();
        let code = lock.setup_code();
        let mut phone = TestPhone::new(1);
        assert!(pair(&mut lock, &mut phone, &code, 0).is_err());

        lock.open_window(0);
        let wrong = PairingCode {
            code: Secret::from([9; 32]),
            ..code.clone()
        };
        assert!(pair(&mut lock, &mut phone, &wrong, 0).is_err());
        assert!(lock.window_open(59_999));
        assert!(pair(&mut lock, &mut phone, &code, 1_000).is_ok());
        assert!(!lock.window_open(1_000));
    }

    #[test]
    fn test_other_owner_hears_about_a_new_phone_once() {
        let mut lock = lock();
        let (first, _) = pair_owner(&mut lock, 1, 0);
        let (second, _) = pair_owner(&mut lock, 2, 0);
        let mut link = connect(&mut lock, &first, 0).unwrap();
        let news = link.status(&mut lock)["new_phones"].clone();
        assert_eq!(news[0]["id"], json!(Bytes::from(second.id())));
        assert_eq!(link.status(&mut lock)["new_phones"], Value::Null);
    }

    #[test]
    fn test_invite_gives_its_role_and_works_once() {
        let mut lock = lock();
        let (_, mut owner) = pair_owner(&mut lock, 1, 0);
        let answer = owner.ask(&mut lock, json!({"cmd": "Invite", "role": "member"}), 0);
        let invite = PairingCode::from_text(answer["code"].as_str().unwrap()).unwrap();
        assert_eq!(invite.kind, PairingKind::Invite);

        let mut member = TestPhone::new(2);
        let (_, role) = pair(&mut lock, &mut member, &invite, 1_000).ok().unwrap();
        assert_eq!(role, Role::Member);
        assert!(pair(&mut lock, &mut TestPhone::new(3), &invite, 1_000).is_err());
    }

    #[test]
    fn test_full_list_is_reported() {
        let mut lock = lock();
        for number in 1..=MAX_PHONES as u8 {
            pair_owner(&mut lock, number, 0);
        }
        lock.open_window(0);
        let code = lock.setup_code();
        let refused = pair(&mut lock, &mut TestPhone::new(99), &code, 0).err();
        assert_eq!(refused, Some(Some(LIST_FULL)));
    }

    #[test]
    fn test_members_cannot_do_what_owners_can() {
        let mut lock = lock();
        let (owner, mut link) = pair_owner(&mut lock, 1, 0);
        let answer = link.ask(&mut lock, json!({"cmd": "Invite", "role": "member"}), 0);
        let invite = PairingCode::from_text(answer["code"].as_str().unwrap()).unwrap();
        let (mut link, _) = pair(&mut lock, &mut TestPhone::new(2), &invite, 0)
            .ok()
            .unwrap();
        let id = json!(Bytes::from(owner.id()));
        for request in [
            json!({"cmd": "Invite", "role": "member"}),
            json!({"cmd": "Phones"}),
            json!({"cmd": "Rename", "id": id, "name": "x"}),
            json!({"cmd": "Remove", "id": id}),
            json!({"cmd": "NewSetupCode"}),
            json!({"cmd": "GetLogs"}),
        ] {
            assert_eq!(link.ask(&mut lock, request, 0), error("owners_only"));
        }
        let action = link.send(&mut lock, json!({"cmd": "Lock"}), 0);
        assert!(matches!(action, Action::Move(_)));
        assert!(link.token(&mut lock, 0).is_string());
    }

    #[test]
    fn test_owner_manages_phones_and_the_last_owner_stays() {
        let mut lock = lock();
        let (first, mut link) = pair_owner(&mut lock, 1, 0);
        let (second, mut removed) = pair_owner(&mut lock, 2, 0);
        let id = |phone: &TestPhone| json!(Bytes::from(phone.id()));
        let ok = json!({"result": "ok"});

        let rename = json!({"cmd": "Rename", "id": id(&second), "name": "Kitchen"});
        assert_eq!(link.ask(&mut lock, rename, 0), ok);
        let list = link.ask(&mut lock, json!({"cmd": "Phones"}), 0);
        assert_eq!(list["phones"][1]["name"], "Kitchen");

        assert!(!removed.session.must_close(&lock, 0));
        let token = removed.token(&mut lock, 0);
        let Action::Move(waiting) =
            removed.send(&mut lock, json!({"cmd": "Unlock", "token": token}), 0)
        else {
            panic!("not passed on")
        };
        let remove = json!({"cmd": "Remove", "id": id(&second)});
        assert_eq!(link.ask(&mut lock, remove.clone(), 0), ok);
        // Its session ends, and a request on its way is refused.
        assert!(removed.session.must_close(&lock, 0));
        assert!(!lock.is_enrolled(waiting.requester));
        assert!(connect(&mut lock, &second, 0).is_none());

        assert_eq!(link.ask(&mut lock, remove, 0), error("not_found"));
        let last = json!({"cmd": "Remove", "id": id(&first)});
        assert_eq!(link.ask(&mut lock, last, 0), error("last_owner"));
    }

    #[test]
    fn test_new_setup_code_replaces_the_old_one() {
        let mut lock = lock();
        let old = lock.setup_code();
        let (_, mut link) = pair_owner(&mut lock, 1, 0);
        let answer = link.ask(&mut lock, json!({"cmd": "NewSetupCode"}), 0);
        let new = PairingCode::from_text(answer["code"].as_str().unwrap()).unwrap();
        lock.open_window(0);
        assert!(pair(&mut lock, &mut TestPhone::new(2), &old, 0).is_err());
        assert!(pair(&mut lock, &mut TestPhone::new(2), &new, 0).is_ok());
    }

    #[test]
    fn test_unlock_carries_the_time_its_token_was_issued() {
        let mut lock = lock();
        let (phone, mut link) = pair_owner(&mut lock, 1, 0);
        let token = link.token(&mut lock, 5_000);
        let unlock = json!({"cmd": "Unlock", "token": token});
        let late = 5_000 + MAX_REQUEST_AGE_MS + 1;
        // The shared permission check sees the age and refuses a late one.
        let Action::Move(request) = link.send(&mut lock, unlock.clone(), late) else {
            panic!("not passed on")
        };
        assert_eq!(
            request,
            permission::Request {
                requester: Requester::Phone(phone.id()),
                action: Move::Unlock,
                started_ms: 5_000,
            }
        );
        assert_eq!(link.ask(&mut lock, unlock, 5_001), error("bad_token"));
        let sealed = link.session.moved(Err(DenyReason::Expired)).unwrap();
        assert_eq!(link.read(&sealed), error("bad_token"));
    }

    #[test]
    fn test_wrong_missing_and_foreign_tokens_are_refused() {
        let mut lock = lock();
        let (_, mut one) = pair_owner(&mut lock, 1, 0);
        let (_, mut two) = pair_owner(&mut lock, 2, 0);
        let unlock = |token: &Value| json!({"cmd": "Unlock", "token": token});
        let foreign = two.token(&mut lock, 0);
        assert_eq!(one.ask(&mut lock, unlock(&foreign), 0), error("bad_token"));

        // One wrong try uses up the right token too.
        let token = one.token(&mut lock, 0);
        assert_eq!(one.ask(&mut lock, unlock(&foreign), 0), error("bad_token"));
        assert_eq!(one.ask(&mut lock, unlock(&token), 0), error("bad_token"));

        // Only the newest token works.
        let old = one.token(&mut lock, 0);
        one.token(&mut lock, 0);
        assert_eq!(one.ask(&mut lock, unlock(&old), 0), error("bad_token"));
        assert_eq!(
            one.ask(&mut lock, unlock(&json!("")), 0),
            error("bad_token")
        );
    }

    #[test]
    fn test_lock_needs_no_token() {
        let mut lock = lock();
        let (phone, mut link) = pair_owner(&mut lock, 1, 0);
        let Action::Move(request) = link.send(&mut lock, json!({"cmd": "Lock"}), 700) else {
            panic!("not passed on")
        };
        assert_eq!(request.requester, Requester::Phone(phone.id()));
        assert_eq!((request.action, request.started_ms), (Move::Lock, 700));
    }

    #[test]
    fn test_passkey_setting_needs_a_check_for_tokens_and_managing() {
        let mut lock = lock();
        let (owner, mut link) = pair_owner(&mut lock, 1, 0);
        link.turn_passkey_on(&mut lock, 0);
        let id = json!(Bytes::from(owner.id()));
        for request in [
            json!({"cmd": "Token"}),
            json!({"cmd": "Invite", "role": "member"}),
            json!({"cmd": "Remove", "id": id}),
            json!({"cmd": "NewSetupCode"}),
            json!({"cmd": "ClearPasskey"}),
        ] {
            assert_eq!(
                link.ask(&mut lock, request.clone(), 0),
                error("check_needed")
            );
            // Being present is not enough: the person must be verified.
            let mut checked = request.clone();
            checked["check"] = link.check(&mut lock, 1, 0);
            assert_eq!(link.ask(&mut lock, checked, 0), error("check_failed"));
        }

        let check = link.check(&mut lock, 5, 0);
        let token = json!({"cmd": "Token", "check": check});
        assert_eq!(link.ask(&mut lock, token.clone(), 0)["result"], "token");
        // A challenge works once, and for 30 seconds.
        assert_eq!(link.ask(&mut lock, token, 0), error("check_failed"));
        let check = link.check(&mut lock, 5, 0);
        let late = json!({"cmd": "Token", "check": check});
        assert_eq!(
            link.ask(&mut lock, late, CHALLENGE_LIFETIME_MS + 1),
            error("check_failed")
        );

        // Locking stays easy.
        let action = link.send(&mut lock, json!({"cmd": "Lock"}), 0);
        assert!(matches!(action, Action::Move(_)));

        let check = link.check(&mut lock, 5, 0);
        let clear = json!({"cmd": "ClearPasskey", "check": check});
        assert_eq!(link.ask(&mut lock, clear, 0), json!({"result": "ok"}));
        assert!(link.token(&mut lock, 0).is_string());
    }

    #[test]
    fn test_passkey_cannot_be_replaced_without_turning_it_off() {
        let mut lock = lock();
        let (_, mut link) = pair_owner(&mut lock, 1, 0);
        let check = link.check(&mut lock, 1, 0);
        let answer = link.ask(&mut lock, set_passkey(check), 0);
        assert_eq!(answer, error("check_failed"));
        link.turn_passkey_on(&mut lock, 0);
        let check = link.check(&mut lock, 5, 0);
        let answer = link.ask(&mut lock, set_passkey(check), 0);
        assert_eq!(answer, error("refused"));
    }

    #[test]
    fn test_slow_and_idle_clients_are_disconnected() {
        let mut lock = lock();
        let session = Session::new(1_000);
        assert!(!session.must_close(&lock, 10_999));
        assert!(session.must_close(&lock, 11_000));

        let (_, mut link) = pair_owner(&mut lock, 1, 0);
        link.send(&mut lock, json!({"cmd": "GetStatus"}), 30_000);
        assert!(!link.session.must_close(&lock, 89_999));
        assert!(link.session.must_close(&lock, 90_000));
    }

    #[test]
    fn test_window_that_closes_during_the_calculation_stops_the_pairing() {
        let mut lock = lock();
        lock.open_window(0);
        let code = lock.setup_code();
        let phone = TestPhone::new(1);
        let entry = Entry::Pairing(code.kind);
        let mut session = Session::new(59_000);
        let (hello, waiting) =
            PhoneHandshake::<TestRng>::start(&lock.keys().public(), entry, None, &code.code)
                .unwrap();
        let (_, reply) = sent(step(
            &mut session,
            &mut lock,
            entry.hello_kind(),
            &hello,
            59_000,
        ))
        .unwrap();
        let ready = waiting.read_reply(&reply).unwrap();
        let signatures = phone.sign(&ready.text_to_sign());
        let (message, _) = ready.enroll(&phone.new_phone("Late"), &signatures).unwrap();
        let rng = &mut TestRng::default();
        let Action::Calculate(job) = session.message(Kind::Sealed, message, &mut lock, 59_900, rng)
        else {
            panic!("not checked")
        };
        let action = session.finish(job.run::<TestRng>(), &mut lock, 60_000, rng);
        assert!(matches!(action, Action::Close));
        assert_eq!(lock.phones().count(), 0);
    }

    #[test]
    fn test_unreadable_request_is_answered_and_the_session_stays() {
        let mut lock = lock();
        let (_, mut link) = pair_owner(&mut lock, 1, 0);
        let answer = link.ask(&mut lock, json!({"cmd": "Open"}), 0);
        assert_eq!(answer, error("invalid"));
        assert!(link.token(&mut lock, 0).is_string());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        #[test]
        fn test_random_messages_never_open_a_session(
            kind in 1u8..=7,
            message in proptest::collection::vec(any::<u8>(), 0..5_399),
        ) {
            let mut lock = lock();
            lock.open_window(0);
            let mut session = Session::new(0);
            if let Some(kind) = Kind::from_byte(kind) {
                step(&mut session, &mut lock, kind, &message, 0);
            }
            prop_assert!(session.phone().is_none());
            prop_assert_eq!(lock.phones().count(), 0);
        }
    }
}
