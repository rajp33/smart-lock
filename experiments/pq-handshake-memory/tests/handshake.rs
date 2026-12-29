//! Attacks and the normal case, run on a computer.

use clatter::HybridHandshakeParams;
use clatter::bytearray::ByteArray;
use clatter::crypto::dh::X25519;
use clatter::crypto::kem::rust_crypto_ml_kem::MlKem768;
use clatter::handshakepattern::noise_hybrid_nk_psk2;
use clatter::traits::{Dh, Handshaker, Kem};
use ml_dsa::signature::Keypair as _;
use ml_dsa::{MlDsa65, Seed, SigningKey};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey as P256SigningKey, VerifyingKey};
use pq_handshake::{
    HELLO_LEN, Handshake, LockKeys, PROLOGUE, REPLY_LEN, Refused, Session, check_ml_dsa,
    check_p256, lock_handshake,
};
use rand_core::{CryptoRng, Error, OsRng, RngCore};

#[derive(Clone, Default)]
struct SystemRng;
impl RngCore for SystemRng {
    fn next_u32(&mut self) -> u32 {
        OsRng.next_u32()
    }
    fn next_u64(&mut self) -> u64 {
        OsRng.next_u64()
    }
    fn fill_bytes(&mut self, bytes: &mut [u8]) {
        OsRng.fill_bytes(bytes);
    }
    fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), Error> {
        OsRng.try_fill_bytes(bytes)
    }
}
impl CryptoRng for SystemRng {}

fn new_lock() -> LockKeys {
    LockKeys {
        classic: X25519::genkey_rng(&mut SystemRng).unwrap(),
        kem: <MlKem768 as Kem>::genkey_rng(&mut SystemRng).unwrap(),
    }
}

/// Connect a phone that trusts `expected` to the lock holding `actual`.
fn connect(
    expected: &LockKeys,
    actual: &LockKeys,
    phone_secret: [u8; 32],
    lock_secret: [u8; 32],
    prologue: &[u8],
) -> Result<(Session, Session), Refused> {
    let params = HybridHandshakeParams::new(noise_hybrid_nk_psk2(), true)
        .with_prologue(prologue)
        .with_rs(expected.classic.public)
        .with_rs_kem(expected.kem.public.clone());
    let mut phone = Handshake::<SystemRng>::new(params).unwrap();
    phone.push_psk(&phone_secret);
    let mut hello = vec![0; 8192];
    let length = phone.write_message(b"PHONEID8", &mut hello).unwrap();
    assert_eq!(length, HELLO_LEN);

    let (id, reply, lock) = lock_handshake::<SystemRng>(actual, &lock_secret, &hello[..length])?;
    assert_eq!(&id, b"PHONEID8");
    assert_eq!(reply.len(), REPLY_LEN);
    phone
        .read_message(&reply, &mut hello)
        .map_err(|_| Refused::Reply)?;
    Ok((phone.finalize().unwrap(), lock))
}

fn signed_text(session: &Session) -> Vec<u8> {
    [
        b"smartlock/1 auth".as_slice(),
        session.get_handshake_hash().as_slice(),
    ]
    .concat()
}

#[test]
fn test_enrolled_phone_is_accepted_and_replay_is_refused() {
    let lock_keys = new_lock();
    let (mut phone, mut lock) =
        connect(&lock_keys, &lock_keys, [1; 32], [1; 32], PROLOGUE).unwrap();
    let text = signed_text(&phone);
    let ml_dsa = SigningKey::<MlDsa65>::from_seed(&Seed::from([5; 32]));
    let ml_dsa_signature = ml_dsa
        .expanded_key()
        .sign_deterministic(&text, b"")
        .unwrap();
    let p256 = P256SigningKey::random(&mut OsRng);
    let p256_signature: Signature = p256.sign(&text);

    let seen_by_lock = signed_text(&lock);
    let ml_dsa_key = ml_dsa.verifying_key().encode();
    let p256_key = VerifyingKey::from(&p256).to_encoded_point(true);
    check_ml_dsa(&ml_dsa_key, &seen_by_lock, &ml_dsa_signature.encode()).unwrap();
    check_p256(
        p256_key.as_bytes(),
        &seen_by_lock,
        &p256_signature.to_bytes(),
    )
    .unwrap();

    let (mut sent, mut read) = (vec![0; 64], vec![0; 64]);
    let length = phone.send(b"unlock", &mut sent).unwrap();
    assert!(lock.receive(&sent[..length], &mut read).is_ok());
    assert!(lock.receive(&sent[..length], &mut read).is_err());
}

#[test]
fn test_wrong_phone_secret_is_refused() {
    let lock = new_lock();
    assert!(connect(&lock, &lock, [1; 32], [2; 32], PROLOGUE).is_err());
}

#[test]
fn test_fake_lock_is_refused_even_with_one_right_key() {
    let (real, other) = (new_lock(), new_lock());
    let only_classic = LockKeys {
        classic: real.classic.clone(),
        kem: other.kem.clone(),
    };
    let only_kem = LockKeys {
        classic: other.classic.clone(),
        kem: real.kem.clone(),
    };
    for fake in [other, only_classic, only_kem] {
        assert!(connect(&real, &fake, [1; 32], [1; 32], PROLOGUE).is_err());
    }
}

#[test]
fn test_different_prologue_is_refused() {
    let lock = new_lock();
    assert!(connect(&lock, &lock, [1; 32], [1; 32], b"smartlock/2 session").is_err());
}

#[test]
fn test_signature_from_another_session_is_refused() {
    let lock = new_lock();
    let (first, _) = connect(&lock, &lock, [1; 32], [1; 32], PROLOGUE).unwrap();
    let (_, second) = connect(&lock, &lock, [1; 32], [1; 32], PROLOGUE).unwrap();
    let key = SigningKey::<MlDsa65>::from_seed(&Seed::from([5; 32]));
    let signature = key
        .expanded_key()
        .sign_deterministic(&signed_text(&first), b"")
        .unwrap();
    assert_eq!(
        check_ml_dsa(
            &key.verifying_key().encode(),
            &signed_text(&second),
            &signature.encode()
        ),
        Err(Refused::MlDsa)
    );
}

#[test]
fn test_board_vectors_work() {
    let keys = LockKeys::from_bytes(
        include_bytes!("../vectors/lock_x25519_public.bin"),
        include_bytes!("../vectors/lock_x25519_secret.bin"),
        include_bytes!("../vectors/lock_mlkem_public.bin"),
        include_bytes!("../vectors/lock_mlkem_secret.bin"),
    );
    let hello = include_bytes!("../vectors/hello.bin");
    let (id, _, _) = lock_handshake::<SystemRng>(&keys, &[9; 32], hello).unwrap();
    assert_eq!(&id, b"PHONEID8");
    let text = include_bytes!("../vectors/signed_text.bin");
    let ml_dsa_key = include_bytes!("../vectors/phone_mldsa_public.bin");
    let ml_dsa_signature = include_bytes!("../vectors/phone_mldsa_signature.bin");
    check_ml_dsa(ml_dsa_key, text, ml_dsa_signature).unwrap();
    let p256_key = include_bytes!("../vectors/phone_p256_public.bin");
    check_p256(
        p256_key,
        text,
        include_bytes!("../vectors/phone_p256_signature.bin"),
    )
    .unwrap();
}
