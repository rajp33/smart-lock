//! A test phone: its keys, and what it can do with a lock.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use ml_dsa::signature::Keypair as _;
use ml_dsa::{MlDsa65, Seed, SigningKey as MlDsaKey};
use p256::ecdsa::SigningKey as P256Key;
use p256::ecdsa::signature::Signer;
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use smart_lock_core::access::crypto::{LockPublicKeys, PairingCode, PhoneKeys, Secret};
use smart_lock_core::access::handshake::{
    Channel, Entry, NewPhone, PhoneHandshake, PhoneSession, Platform, is_valid_name,
};
use smart_lock_core::access::message::Kind;
use smart_lock_core::access::request::Bytes;
use smart_lock_core::access::session::LIST_FULL;

use crate::link::{Air, Heard, Link};

/// A phone's keys. Test keys only: they are saved without protection.
#[derive(Clone)]
pub struct Phone {
    ml_dsa_seed: [u8; 32],
    ml_dsa: MlDsaKey<MlDsa65>,
    p256: P256Key,
    /// The lock it is paired with.
    pub paired: Option<Paired>,
}

/// What a phone keeps about its lock.
#[derive(Clone)]
pub struct Paired {
    /// The lock's public keys.
    pub lock: LockPublicKeys,
    /// The secret that the lock gave this phone.
    pub secret: Secret,
}

/// How a phone is saved.
#[derive(Serialize, Deserialize)]
struct Saved {
    warning: String,
    ml_dsa_seed: Bytes,
    p256: Bytes,
    lock: Option<Bytes>,
    secret: Option<Bytes>,
}

fn random() -> [u8; 32] {
    let mut bytes = [0; 32];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

impl Phone {
    /// Make a phone with new keys.
    pub fn new() -> Self {
        let seed = random();
        Self {
            ml_dsa_seed: seed,
            ml_dsa: MlDsaKey::from_seed(&Seed::from(seed)),
            p256: P256Key::from_slice(&random()).expect("almost every number is a key"),
            paired: None,
        }
    }

    /// Load a saved phone. `None` if there is no such file.
    pub fn load(path: &Path) -> Result<Option<Self>> {
        let text = match std::fs::read(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let phone = Self::from_json(&text);
        phone
            .map(Some)
            .with_context(|| format!("{} is damaged", path.display()))
    }

    fn from_json(text: &[u8]) -> Result<Self> {
        let saved: Saved = serde_json::from_slice(text)?;
        let secret = |bytes: &Bytes| <[u8; 32]>::try_from(&bytes.0[..]);
        let seed = secret(&saved.ml_dsa_seed)?;
        let paired = match (&saved.lock, &saved.secret) {
            (Some(lock), Some(saved_secret)) => Some(Paired {
                lock: LockPublicKeys::from_bytes(&lock.0).context("wrong length")?,
                secret: secret(saved_secret)?.into(),
            }),
            _ => None,
        };
        Ok(Self {
            ml_dsa_seed: seed,
            ml_dsa: MlDsaKey::from_seed(&Seed::from(seed)),
            p256: P256Key::from_slice(&saved.p256.0)
                .ok()
                .context("not a P-256 key")?,
            paired,
        })
    }

    fn to_json(&self) -> Result<Vec<u8>> {
        let paired = self.paired.as_ref();
        Ok(serde_json::to_vec_pretty(&Saved {
            warning: "Private test keys. Anyone with this file can open the lock.".into(),
            ml_dsa_seed: Bytes(self.ml_dsa_seed.to_vec()),
            p256: Bytes(self.p256.to_bytes().to_vec()),
            lock: paired.map(|p| Bytes(p.lock.as_bytes().to_vec())),
            secret: paired.map(|p| Bytes(p.secret.as_bytes().to_vec())),
        })?)
    }

    /// Save this phone, readable only by this user.
    pub fn save(&self, path: &Path) -> Result<()> {
        use std::io::Write;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // Complete before it replaces the old file.
        let new = path.with_extension("new");
        let _ = std::fs::remove_file(&new);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&new)?;
        file.write_all(&self.to_json()?)?;
        file.sync_all()?;
        std::fs::rename(&new, path)?;
        Ok(())
    }

    /// Its public keys.
    pub fn keys(&self) -> PhoneKeys {
        let ml_dsa = self.ml_dsa.verifying_key().encode();
        let p256 = self.p256.verifying_key().to_sec1_point(true);
        PhoneKeys::from_bytes(&[&ml_dsa[..], p256.as_bytes()].concat())
            .expect("both keys have a fixed length")
    }

    /// Its id, as the lock writes it.
    pub fn id(&self) -> Value {
        json!(Bytes::from(self.keys().id()))
    }

    /// Sign with both keys.
    pub fn sign(&self, text: &[u8]) -> Vec<u8> {
        let ml_dsa = self
            .ml_dsa
            .expanded_key()
            .sign_deterministic(text, b"")
            .expect("an empty context is allowed")
            .encode();
        let p256: p256::ecdsa::Signature = self.p256.sign(text);
        [&ml_dsa[..], &p256.to_bytes()].concat()
    }

    /// Start a session as an enrolled phone, up to the lock's own proof.
    pub async fn greet(&self, link: &mut Link) -> Result<PhoneSession> {
        let paired = self
            .paired
            .as_ref()
            .context("this phone isn't paired yet")?;
        let id = Some(self.keys().id());
        let (hello, waiting) =
            PhoneHandshake::<OsRng>::start(&paired.lock, Entry::Enrolled, id, &paired.secret)
                .context("could not start the handshake")?;
        link.send(Kind::Hello, &hello).await?;
        let reply = link.expect(Kind::Reply).await?;
        waiting
            .read_reply(&reply)
            .context("this isn't the paired lock, or it uses another secret")
    }

    /// Connect as an enrolled phone.
    pub async fn connect(&self, air: &impl Air) -> Result<Client> {
        let mut link = air.connect().await?;
        let session = self.greet(&mut link).await?;
        let signatures = self.sign(&session.text_to_sign());
        let (proof, channel) = session.prove(&signatures).context("could not sign")?;
        link.send(Kind::Sealed, &proof).await?;
        let mut client = Client {
            link,
            channel,
            status: Value::Null,
        };
        client.status = client.read().await?;
        Ok(client)
    }

    /// Get the lock's keys and start pairing, up to the lock's own proof.
    pub async fn greet_with_code(
        link: &mut Link,
        code: &PairingCode,
    ) -> Result<(PhoneSession, LockPublicKeys)> {
        link.send(Kind::GetKeys, &[]).await?;
        let keys = link
            .expect(Kind::Keys)
            .await
            .context("the lock isn't open for pairing")?;
        let lock = LockPublicKeys::from_bytes(&keys).context("the lock's keys are incomplete")?;
        if lock.fingerprint() != code.fingerprint {
            bail!("this code belongs to another lock");
        }
        let entry = Entry::Pairing(code.kind);
        let (hello, waiting) = PhoneHandshake::<OsRng>::start(&lock, entry, None, &code.code)
            .context("could not start the handshake")?;
        link.send(entry.hello_kind(), &hello).await?;
        let reply = link
            .expect(Kind::Reply)
            .await
            .context("the lock doesn't take this kind of code now")?;
        let session = waiting
            .read_reply(&reply)
            .context("the code is wrong, or this isn't the real lock")?;
        Ok((session, lock))
    }

    /// Pair with a setup code or an invite. The caller saves the phone.
    pub async fn pair(&mut self, air: &impl Air, code: &PairingCode, name: &str) -> Result<Client> {
        if !is_valid_name(name) {
            bail!("the name must have 1 to 24 characters");
        }
        let mut link = air.connect().await?;
        let (session, lock) = Self::greet_with_code(&mut link, code).await?;
        let signatures = self.sign(&session.text_to_sign());
        let new = NewPhone {
            keys: self.keys(),
            name: name.into(),
            platform: match std::env::consts::OS {
                "macos" => Platform::Mac,
                "windows" => Platform::Windows,
                "linux" => Platform::Linux,
                _ => Platform::Other,
            },
        };
        let (message, mut channel) = session
            .enroll(&new, &signatures)
            .context("could not sign")?;
        link.send(Kind::Sealed, &message).await?;
        let sealed = link.expect(Kind::Sealed).await?;
        let answer = channel.open(&sealed).context("the answer was changed")?;
        if answer == [LIST_FULL] {
            bail!("the lock has no room for another phone");
        }
        let secret: [u8; 32] = answer
            .get(..32)
            .and_then(|secret| secret.try_into().ok())
            .context("the lock's answer is incomplete")?;
        self.paired = Some(Paired {
            lock,
            secret: secret.into(),
        });
        Ok(Client {
            link,
            channel,
            status: Value::Null,
        })
    }
}

/// An accepted phone's connection.
pub struct Client {
    /// The connection itself, for the attacks.
    pub link: Link,
    /// The encryption, for the attacks.
    pub channel: Channel,
    /// The last status the lock sent.
    pub status: Value,
}

impl Client {
    async fn read(&mut self) -> Result<Value> {
        let sealed = self.link.expect(Kind::Sealed).await?;
        self.open(&sealed)
    }

    fn open(&mut self, sealed: &[u8]) -> Result<Value> {
        let json = self
            .channel
            .open(sealed)
            .context("the lock's message was changed")?;
        Ok(serde_json::from_slice(&json)?)
    }

    /// Encrypt a request without sending it.
    pub fn seal(&mut self, request: &Value) -> Result<Vec<u8>> {
        self.channel
            .seal(request.to_string().as_bytes())
            .context("could not encrypt")
    }

    /// Send a request and return the answer, which may be a refusal.
    pub async fn ask(&mut self, request: &Value) -> Result<Value> {
        let sealed = self.seal(request)?;
        self.link.send(Kind::Sealed, &sealed).await?;
        loop {
            let answer = self.read().await?;
            if answer["result"] != "status" {
                return Ok(answer);
            }
            // News that crossed our request, or the answer to it.
            self.status = answer;
            if request["cmd"] == "GetStatus" {
                return Ok(self.status.clone());
            }
        }
    }

    /// Send a request. A refusal is an error.
    pub async fn request(&mut self, request: Value) -> Result<Value> {
        let answer = self.ask(&request).await?;
        if answer["result"] == "error" {
            bail!(
                "the lock refused {}: {}",
                request["cmd"].as_str().unwrap_or("this"),
                answer["code"].as_str().unwrap_or("no reason")
            );
        }
        Ok(answer)
    }

    /// Unlock with a fresh token.
    pub async fn unlock(&mut self) -> Result<()> {
        let token = self.request(json!({"cmd": "Token"})).await?["token"].clone();
        self.request(json!({"cmd": "Unlock", "token": token}))
            .await?;
        Ok(())
    }

    /// Wait for the next status that the lock sends on its own.
    pub async fn news(&mut self, limit: Duration) -> Result<Option<Value>> {
        match self.link.hear(limit).await? {
            Heard::Message(Kind::Sealed, sealed) => {
                self.status = self.open(&sealed)?;
                Ok(Some(self.status.clone()))
            }
            Heard::Message(kind, _) => bail!("the lock sent {kind:?}"),
            Heard::HungUp => bail!("the lock disconnected"),
            Heard::Silence => Ok(None),
        }
    }

    /// Wait until the lock reports `position`, or a jam.
    pub async fn wait_for(&mut self, position: &str) -> Result<()> {
        // An earlier status may be from before the movement.
        self.request(json!({"cmd": "GetStatus"})).await?;
        for _ in 0..20 {
            if self.status["jammed"] == true {
                bail!("the lock reports a jam");
            }
            if self.status["lock"] == position {
                return Ok(());
            }
            if self.news(Duration::from_secs(5)).await?.is_none() {
                break;
            }
        }
        bail!("the lock did not become {position}")
    }

    /// Disconnect.
    pub async fn close(self) {
        self.link.close().await;
    }
}
