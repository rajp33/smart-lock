//! Attacks that the lock must refuse. None of them moves the motor.

use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use rand_core::{OsRng, RngCore};
use serde_json::{Value, json};
use smart_lock_core::access::crypto::{ML_DSA_SIGNATURE_LEN, PairingCode, PairingKind, Secret};
use smart_lock_core::access::handshake::{Entry, HELLO_LEN, PROOF_LEN, PhoneHandshake};
use smart_lock_core::access::message::{Kind, MAX_BEFORE_ACCEPTANCE, pieces};
use smart_lock_core::access::request::{Bytes, MAX_REQUEST_LEN};
use smart_lock_core::access::session::{HANDSHAKE_LIMIT_MS, IDLE_LIMIT_MS};
use tokio::time::Instant;

use crate::link::{Air, Heard, Link};
use crate::phone::{Client, Phone};

/// The name of the phone that is added for a few of the attacks.
const GUEST: &str = "attack test";
/// Extra time for the lock to hang up after its own limit.
const MARGIN: Duration = Duration::from_secs(4);
const PROMPT: Duration = Duration::from_secs(5);

/// How many attacks were refused, and which weren't.
#[derive(Debug, Default)]
pub struct Report {
    /// Attacks that were refused.
    pub refused: usize,
    /// Attacks that were not, or could not be tried.
    pub failed: Vec<String>,
}

impl Report {
    fn note(&mut self, name: &str, result: Result<()>) {
        match result {
            Ok(()) => {
                println!("  ok      {name}");
                self.refused += 1;
            }
            Err(error) => {
                println!("  FAILED  {name}: {error:#}");
                self.failed.push(name.into());
            }
        }
    }
}

/// The lock must disconnect without an answer.
async fn hangs_up(mut link: Link, within: Duration) -> Result<()> {
    match link.hear(within).await? {
        Heard::HungUp => Ok(()),
        Heard::Message(kind, _) => bail!("the lock answered with {kind:?}"),
        Heard::Silence => bail!("the lock stayed connected"),
    }
}

/// The lock must hang up at its limit, and not much sooner.
async fn hangs_up_at(link: Link, limit_ms: u64) -> Result<()> {
    let start = Instant::now();
    let limit = Duration::from_millis(limit_ms);
    // The emulator's clock runs a little slow.
    hangs_up(link, limit + limit / 10 + MARGIN).await?;
    ensure!(
        start.elapsed() + MARGIN >= limit,
        "the lock disconnected after only {} s",
        start.elapsed().as_secs()
    );
    Ok(())
}

/// Send pieces that the lock may refuse at any point.
async fn send_until_refused(link: &Link, kind: Kind, message: &[u8]) {
    // A failure here means that the lock hung up, which `hangs_up` confirms.
    let _ = link.send(kind, message).await;
}

fn random(len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

async fn refuses(client: &mut Client, request: Value, code: &str) -> Result<()> {
    let answer = client.ask(&request).await?;
    ensure!(
        answer == json!({"result": "error", "code": code}),
        "the lock answered {answer}"
    );
    Ok(())
}

async fn unknown_phone(air: &impl Air, phone: &Phone) -> Result<()> {
    let mut stranger = Phone::new();
    stranger.paired = phone.paired.clone();
    let mut link = air.connect().await?;
    ensure!(
        stranger.greet(&mut link).await.is_err(),
        "the lock answered"
    );
    hangs_up(link, PROMPT).await
}

/// Knows an enrolled phone's id, but not its secret.
async fn wrong_secret(air: &impl Air, phone: &Phone) -> Result<()> {
    let lock = &phone.paired.as_ref().context("not paired")?.lock;
    let guess = Secret::random(&mut OsRng);
    let id = Some(phone.keys().id());
    let (hello, waiting) = PhoneHandshake::<OsRng>::start(lock, Entry::Enrolled, id, &guess)
        .context("could not start")?;
    let mut link = air.connect().await?;
    link.send(Kind::Hello, &hello).await?;
    let reply = link.expect(Kind::Reply).await?;
    ensure!(
        waiting.read_reply(&reply).is_none(),
        "the reply could be read"
    );
    send_until_refused(&link, Kind::Sealed, &random(PROOF_LEN)).await;
    hangs_up(link, PROMPT).await
}

/// Has the secret, but only one of the phone's two private keys.
async fn one_wrong_signature(air: &impl Air, phone: &Phone, ml_dsa: bool) -> Result<()> {
    let mut link = air.connect().await?;
    let session = phone.greet(&mut link).await?;
    let mut signatures = phone.sign(&session.text_to_sign());
    let wrong = Phone::new().sign(&session.text_to_sign());
    let part = if ml_dsa {
        0..ML_DSA_SIGNATURE_LEN
    } else {
        ML_DSA_SIGNATURE_LEN..signatures.len()
    };
    signatures[part.clone()].copy_from_slice(&wrong[part]);
    let (proof, _) = session.prove(&signatures).context("could not sign")?;
    send_until_refused(&link, Kind::Sealed, &proof).await;
    hangs_up(link, PROMPT).await
}

async fn replayed_connection(air: &impl Air, phone: &Phone) -> Result<()> {
    let paired = phone.paired.as_ref().context("not paired")?;
    let id = Some(phone.keys().id());
    let (hello, waiting) =
        PhoneHandshake::<OsRng>::start(&paired.lock, Entry::Enrolled, id, &paired.secret)
            .context("could not start")?;
    let mut link = air.connect().await?;
    link.send(Kind::Hello, &hello).await?;
    let reply = link.expect(Kind::Reply).await?;
    let session = waiting.read_reply(&reply).context("could not read")?;
    let signatures = phone.sign(&session.text_to_sign());
    let (proof, _) = session.prove(&signatures).context("could not sign")?;
    link.send(Kind::Sealed, &proof).await?;
    link.expect(Kind::Sealed)
        .await
        .context("the real connection failed")?;
    link.close().await;

    let mut link = air.connect().await?;
    link.send(Kind::Hello, &hello).await?;
    link.expect(Kind::Reply).await?;
    send_until_refused(&link, Kind::Sealed, &proof).await;
    hangs_up(link, PROMPT).await
}

async fn changed_hello(air: &impl Air, phone: &Phone) -> Result<()> {
    let paired = phone.paired.as_ref().context("not paired")?;
    let id = Some(phone.keys().id());
    let (mut hello, _) =
        PhoneHandshake::<OsRng>::start(&paired.lock, Entry::Enrolled, id, &paired.secret)
            .context("could not start")?;
    let last = hello.len() - 1;
    hello[last] ^= 1;
    let link = air.connect().await?;
    send_until_refused(&link, Kind::Hello, &hello).await;
    hangs_up(link, PROMPT).await
}

async fn repeated_request(air: &impl Air, phone: &Phone) -> Result<()> {
    let mut client = phone.connect(air).await?;
    let sealed = client.seal(&json!({"cmd": "Challenge"}))?;
    client.link.send(Kind::Sealed, &sealed).await?;
    client.link.expect(Kind::Sealed).await?;
    send_until_refused(&client.link, Kind::Sealed, &sealed).await;
    hangs_up(client.link, PROMPT).await
}

async fn changed_request(air: &impl Air, phone: &Phone) -> Result<()> {
    let mut client = phone.connect(air).await?;
    let mut sealed = client.seal(&json!({"cmd": "Challenge"}))?;
    sealed[3] ^= 1;
    send_until_refused(&client.link, Kind::Sealed, &sealed).await;
    hangs_up(client.link, PROMPT).await
}

async fn skipped_request(air: &impl Air, phone: &Phone) -> Result<()> {
    let mut client = phone.connect(air).await?;
    let _held_back = client.seal(&json!({"cmd": "Challenge"}))?;
    let second = client.seal(&json!({"cmd": "Challenge"}))?;
    send_until_refused(&client.link, Kind::Sealed, &second).await;
    hangs_up(client.link, PROMPT).await
}

async fn request_before_proof(air: &impl Air) -> Result<()> {
    let link = air.connect().await?;
    send_until_refused(&link, Kind::Sealed, br#"{"cmd":"Lock"}"#).await;
    hangs_up(link, PROMPT).await
}

async fn oversized(air: &impl Air, kind: Kind, len: usize) -> Result<()> {
    let link = air.connect().await?;
    send_until_refused(&link, kind, &random(len)).await;
    hangs_up(link, PROMPT).await
}

async fn oversized_request(air: &impl Air, phone: &Phone) -> Result<()> {
    let client = phone.connect(air).await?;
    send_until_refused(&client.link, Kind::Sealed, &random(MAX_REQUEST_LEN + 100)).await;
    hangs_up(client.link, PROMPT).await
}

/// Random pieces of an unknown kind, or mixed-up kinds.
async fn nonsense(air: &impl Air) -> Result<()> {
    for first in [0, 8, 0x7f, 0x80, 0xff] {
        let link = air.connect().await?;
        let mut piece = random(20);
        piece[0] = first;
        let _ = link.send_piece(piece).await;
        hangs_up(link, PROMPT)
            .await
            .with_context(|| format!("first byte {first:#04x}"))?;
    }
    let link = air.connect().await?;
    let _ = link.send_piece(vec![Kind::Hello as u8 | 0x80, 1]).await;
    let _ = link.send_piece(vec![Kind::HelloSetup as u8, 1]).await;
    hangs_up(link, PROMPT).await.context("mixed kinds")
}

async fn half_a_hello(air: &impl Air) -> Result<()> {
    let link = air.connect().await?;
    let first = pieces(Kind::Hello, &random(HELLO_LEN), link.piece_len())
        .next()
        .context("no pieces")?;
    link.send_piece(first).await?;
    hangs_up_at(link, HANDSHAKE_LIMIT_MS).await
}

async fn setup_code_without_the_button(air: &impl Air, phone: &Phone) -> Result<()> {
    let lock = &phone.paired.as_ref().context("not paired")?.lock;
    let entry = Entry::Pairing(PairingKind::SetupCode);
    let guess = Secret::random(&mut OsRng);
    let (hello, _) =
        PhoneHandshake::<OsRng>::start(lock, entry, None, &guess).context("could not start")?;
    let link = air.connect().await?;
    send_until_refused(&link, entry.hello_kind(), &hello).await;
    hangs_up(link, PROMPT).await
}

async fn tokens(air: &impl Air, phone: &Phone, report: &mut Report) -> Result<()> {
    let mut client = phone.connect(air).await?;
    let get = json!({"cmd": "Token"});
    let unlock = |token: &Value| json!({"cmd": "Unlock", "token": token});

    let made_up = json!(Bytes(random(16)));
    let result = refuses(&mut client, unlock(&made_up), "bad_token").await;
    report.note("unlock with a made-up token", result);

    let result = refuses(&mut client, json!({"cmd": "Unlock"}), "invalid").await;
    report.note("unlock without a token", result);

    let late = client.request(get.clone()).await?["token"].clone();
    tokio::time::sleep(Duration::from_millis(3_500)).await;
    let result = refuses(&mut client, unlock(&late), "bad_token").await;
    report.note("unlock held back for 3.5 seconds", result);
    let result = refuses(&mut client, unlock(&late), "bad_token").await;
    report.note("the same token again", result);

    let other = client.request(get).await?["token"].clone();
    client.close().await;
    let mut client = phone.connect(air).await?;
    let result = refuses(&mut client, unlock(&other), "bad_token").await;
    report.note("a token from another connection", result);
    client.close().await;
    Ok(())
}

async fn wrong_invite(air: &impl Air, invite: &PairingCode) -> Result<()> {
    let guess = PairingCode {
        code: Secret::random(&mut OsRng),
        ..invite.clone()
    };
    let mut link = air.connect().await?;
    ensure!(
        Phone::greet_with_code(&mut link, &guess).await.is_err(),
        "the lock accepted the code"
    );
    send_until_refused(&link, Kind::Sealed, &random(MAX_BEFORE_ACCEPTANCE)).await;
    hangs_up(link, PROMPT).await
}

/// Attacks by someone who was invited, and by someone who was removed.
async fn guest(
    air: &impl Air,
    owner: &Phone,
    invite: &PairingCode,
    report: &mut Report,
) -> Result<()> {
    // The lock keeps invites only in memory, so this also shows that none of
    // the attacks before it made the lock restart.
    let mut guest = Phone::new();
    let client = guest.pair(air, invite, GUEST).await.context(
        "the invite from before the attacks no longer works. Did the lock restart? Check its log",
    )?;
    client.close().await;

    let mut client = guest.connect(air).await?;
    for (name, request) in [
        (
            "a member invites someone",
            json!({"cmd": "Invite", "role": "owner"}),
        ),
        (
            "a member removes the owner",
            json!({"cmd": "Remove", "id": owner.id()}),
        ),
        (
            "a member asks for a new setup code",
            json!({"cmd": "NewSetupCode"}),
        ),
        ("a member reads the phone list", json!({"cmd": "Phones"})),
        ("a member reads the log", json!({"cmd": "GetLogs"})),
    ] {
        let result = refuses(&mut client, request, "owners_only").await;
        report.note(name, result);
    }
    client.close().await;

    let mut late = Phone::new();
    let result = match late.pair(air, invite, GUEST).await {
        Ok(client) => {
            client.close().await;
            Err(anyhow::anyhow!("the lock added a second phone"))
        }
        Err(_) => Ok(()),
    };
    report.note("an invite that was used before", result);

    remove_guests(air, owner).await?;
    let mut link = air.connect().await?;
    let result = match guest.greet(&mut link).await {
        Ok(_) => Err(anyhow::anyhow!("the lock answered")),
        Err(_) => hangs_up(link, PROMPT).await,
    };
    report.note("a phone that was removed", result);
    Ok(())
}

/// Remove what the attacks added, also after a run that was cut short.
async fn remove_guests(air: &impl Air, owner: &Phone) -> Result<()> {
    let mut client = owner.connect(air).await?;
    let list = client.request(json!({"cmd": "Phones"})).await?;
    for phone in list["phones"].as_array().into_iter().flatten() {
        if phone["name"] == GUEST {
            client
                .request(json!({"cmd": "Remove", "id": phone["id"]}))
                .await?;
        }
    }
    client.close().await;
    Ok(())
}

/// Try every attack. Takes about two minutes, because some of them wait.
pub async fn run(air: &impl Air, phone: &Phone) -> Result<Report> {
    let mut report = Report::default();
    let mut client = phone.connect(air).await?;
    let before = client.status["lock"].clone();
    let is_owner = client.status["role"] == "owner";
    let invite = if is_owner {
        let answer = client
            .request(json!({"cmd": "Invite", "role": "member"}))
            .await?;
        let code = answer["code"].as_str().and_then(PairingCode::from_text);
        Some(code.context("the invite can't be read")?)
    } else {
        None
    };
    client.close().await;

    println!("Strangers:");
    report.note("unknown phone", unknown_phone(air, phone).await);
    report.note(
        "enrolled id with a guessed secret",
        wrong_secret(air, phone).await,
    );
    report.note(
        "stolen secret, wrong ML-DSA key",
        one_wrong_signature(air, phone, true).await,
    );
    report.note(
        "stolen secret, wrong P-256 key",
        one_wrong_signature(air, phone, false).await,
    );
    report.note(
        "setup code without the button",
        setup_code_without_the_button(air, phone).await,
    );
    if let Some(invite) = &invite {
        report.note("guessed invite", wrong_invite(air, invite).await);
    }

    println!("Recorded or changed messages:");
    report.note("a whole recorded connection", {
        replayed_connection(air, phone).await
    });
    report.note("a changed hello", changed_hello(air, phone).await);
    report.note("a repeated request", repeated_request(air, phone).await);
    report.note("a changed request", changed_request(air, phone).await);
    report.note("a skipped request", skipped_request(air, phone).await);

    println!("Unlock tokens:");
    if let Err(error) = tokens(air, phone, &mut report).await {
        report.note("the token attacks", Err(error));
    }

    println!("Broken messages:");
    report.note("a request before proof", request_before_proof(air).await);
    report.note("nonsense", nonsense(air).await);
    report.note(
        "a hello that is too long",
        oversized(air, Kind::Hello, HELLO_LEN + 600).await,
    );
    report.note(
        "a message from the lock's side",
        oversized(air, Kind::Reply, 100).await,
    );
    report.note(
        "a request that is too long",
        oversized_request(air, phone).await,
    );

    println!("Slow connections (this takes over a minute):");
    let silent = async { hangs_up_at(air.connect().await?, HANDSHAKE_LIMIT_MS).await };
    report.note("someone who says nothing", silent.await);
    report.note("someone who stops halfway", half_a_hello(air).await);
    let idle = async { hangs_up_at(phone.connect(air).await?.link, IDLE_LIMIT_MS).await };
    report.note("an enrolled phone that goes quiet", idle.await);

    match &invite {
        Some(invite) => {
            println!("Guests:");
            if let Err(error) = guest(air, phone, invite, &mut report).await {
                report.note("the guest attacks", Err(error));
            }
            if let Err(error) = remove_guests(air, phone).await {
                report.note("removing the test phone", Err(error));
            }
        }
        None => println!("Guests: skipped, because only an owner can make an invite."),
    }

    let still_works = async {
        let client = phone.connect(air).await?;
        let after = client.status["lock"].clone();
        client.close().await;
        ensure!(after == before, "the lock went from {before} to {after}");
        Ok(())
    };
    println!("Afterwards:");
    report.note(
        "the lock hasn't moved, and this phone still works",
        still_works.await,
    );
    Ok(report)
}
