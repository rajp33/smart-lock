//! Writes the fixed test data the board uses. The keys are public test keys made from a
//! fixed seed. Never use them for a real lock.

use std::cell::RefCell;
use std::path::Path;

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
use pq_handshake::{Handshake, PROLOGUE};
use rand_chacha::ChaCha20Rng;
use rand_core::{CryptoRng, Error, RngCore, SeedableRng};

thread_local! {
    static RNG: RefCell<ChaCha20Rng> = RefCell::new(ChaCha20Rng::seed_from_u64(1));
}

#[derive(Clone, Default)]
struct FixedRng;

impl RngCore for FixedRng {
    fn next_u32(&mut self) -> u32 {
        RNG.with_borrow_mut(|rng| rng.next_u32())
    }
    fn next_u64(&mut self) -> u64 {
        RNG.with_borrow_mut(|rng| rng.next_u64())
    }
    fn fill_bytes(&mut self, bytes: &mut [u8]) {
        RNG.with_borrow_mut(|rng| rng.fill_bytes(bytes));
    }
    fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), Error> {
        self.fill_bytes(bytes);
        Ok(())
    }
}
impl CryptoRng for FixedRng {}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("vectors");
    let save = |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).unwrap();

    let classic = X25519::genkey_rng(&mut FixedRng).unwrap();
    let kem = <MlKem768 as Kem>::genkey_rng(&mut FixedRng).unwrap();
    save("lock_x25519_public.bin", classic.public.as_slice());
    save("lock_x25519_secret.bin", classic.secret.as_slice());
    save("lock_mlkem_public.bin", kem.public.as_slice());
    save("lock_mlkem_secret.bin", kem.secret.as_slice());

    let params = HybridHandshakeParams::new(noise_hybrid_nk_psk2(), true)
        .with_prologue(PROLOGUE)
        .with_rs(classic.public)
        .with_rs_kem(kem.public.clone());
    let mut phone = Handshake::<FixedRng>::new(params).unwrap();
    phone.push_psk(&[9; 32]);
    let mut hello = vec![0; 8192];
    let length = phone.write_message(b"PHONEID8", &mut hello).unwrap();
    save("hello.bin", &hello[..length]);

    // On the board the signed text is fixed. Its length matches the real one.
    let message = [b"smartlock/1 auth".as_slice(), &[7; 32]].concat();
    save("signed_text.bin", &message);

    let ml_dsa = SigningKey::<MlDsa65>::from_seed(&Seed::from([5; 32]));
    let signature = ml_dsa
        .expanded_key()
        .sign_deterministic(&message, b"")
        .unwrap();
    save("phone_mldsa_public.bin", &ml_dsa.verifying_key().encode());
    save("phone_mldsa_signature.bin", &signature.encode());

    let p256 = P256SigningKey::from_slice(&[6; 32]).unwrap();
    let signature: Signature = p256.sign(&message);
    save(
        "phone_p256_public.bin",
        VerifyingKey::from(&p256).to_encoded_point(true).as_bytes(),
    );
    save("phone_p256_signature.bin", &signature.to_bytes());
}
