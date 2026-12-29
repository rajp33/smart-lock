//! The lock's share of the proposed quantum-safe handshake, for measurement only.
//!
//! This is not product code. The host tests and the board test both call the functions
//! here, so what is measured on the board is what is checked on the computer.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod kem;

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use clatter::bytearray::ByteArray;
use clatter::crypto::cipher::AesGcm;
use clatter::crypto::dh::X25519;
use clatter::crypto::hash::Sha256;
use clatter::handshakepattern::noise_hybrid_nk_psk2;
use clatter::traits::{Dh, Handshaker, Kem, Rng};
use clatter::transportstate::TransportState;
use clatter::{HybridHandshakeCore, HybridHandshakeParams, KeyPair};
use ml_dsa::{MlDsa65, Signature as MlDsaSignature, VerifyingKey as MlDsaKey};
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature as P256Signature, VerifyingKey as P256Key};

pub use kem::MlKem768;

/// Length of the phone id carried in the hello.
pub const PHONE_ID_LEN: usize = 8;
/// Length of the everyday hello, phone id included.
pub const HELLO_LEN: usize = 2328;
/// Length of the lock's reply.
pub const REPLY_LEN: usize = 2320;
/// Prologue both sides must agree on.
pub const PROLOGUE: &[u8] = b"smartlock/1 session";

/// The X25519 half of the lock's keys.
pub type ClassicKeys = KeyPair<<X25519 as Dh>::PubKey, <X25519 as Dh>::PrivateKey>;
/// The ML-KEM-768 half of the lock's keys.
pub type KemKeys = KeyPair<<MlKem768 as Kem>::PubKey, <MlKem768 as Kem>::SecretKey>;
/// An encrypted session.
pub type Session = TransportState<AesGcm, Sha256>;
/// A hybrid handshake in progress.
pub type Handshake<R> = HybridHandshakeCore<X25519, MlKem768, MlKem768, AesGcm, Sha256, R>;

/// Why a handshake step was refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refused {
    /// The handshake could not be set up.
    Setup,
    /// The hello could not be decrypted.
    Hello,
    /// The reply could not be produced.
    Reply,
    /// The ML-DSA-65 signature is wrong.
    MlDsa,
    /// The P-256 signature is wrong.
    P256,
}

/// The lock's long-term keys.
#[derive(Clone)]
pub struct LockKeys {
    /// X25519 key pair.
    pub classic: ClassicKeys,
    /// ML-KEM-768 key pair.
    pub kem: KemKeys,
}

impl LockKeys {
    /// Load the keys from raw bytes of the right lengths.
    pub fn from_bytes(
        classic_public: &[u8],
        classic_secret: &[u8],
        kem_public: &[u8],
        kem_secret: &[u8],
    ) -> Self {
        Self {
            classic: KeyPair {
                public: ByteArray::from_slice(classic_public),
                secret: ByteArray::from_slice(classic_secret),
            },
            kem: KeyPair {
                public: ByteArray::from_slice(kem_public),
                secret: ByteArray::from_slice(kem_secret),
            },
        }
    }
}

/// Read a hello and write the reply, as the lock does for every connection.
pub fn lock_handshake<R: Rng>(
    keys: &LockKeys,
    phone_secret: &[u8; 32],
    hello: &[u8],
) -> Result<([u8; PHONE_ID_LEN], Vec<u8>, Session), Refused> {
    let params = HybridHandshakeParams::new(noise_hybrid_nk_psk2(), false)
        .with_prologue(PROLOGUE)
        .with_s(keys.classic.clone())
        .with_s_kem(keys.kem.clone());
    let mut lock = Handshake::<R>::new(params).map_err(|_| Refused::Setup)?;

    let mut plain = vec![0; hello.len()];
    let read = lock
        .read_message(hello, &mut plain)
        .map_err(|_| Refused::Hello)?;
    let phone_id = plain[..read].try_into().map_err(|_| Refused::Hello)?;

    // The product looks the secret up by phone id at this point.
    lock.push_psk(phone_secret);
    let mut reply = vec![0; REPLY_LEN];
    let written = lock
        .write_message(&[], &mut reply)
        .map_err(|_| Refused::Reply)?;
    reply.truncate(written);

    let session = lock.finalize().map_err(|_| Refused::Reply)?;
    Ok((phone_id, reply, session))
}

/// Check the phone's ML-DSA-65 signature.
///
/// Each step has a stack frame of its own, so their stack space doesn't add up.
pub fn check_ml_dsa(key: &[u8], message: &[u8], signature: &[u8]) -> Result<(), Refused> {
    let signature = decode_ml_dsa_signature(signature)?;
    let key = decode_ml_dsa_key(key)?;
    verify_ml_dsa(&key, message, &signature)
}

#[inline(never)]
fn decode_ml_dsa_signature(signature: &[u8]) -> Result<Box<MlDsaSignature<MlDsa65>>, Refused> {
    let signature = signature.try_into().map_err(|_| Refused::MlDsa)?;
    MlDsaSignature::decode(signature)
        .map(Box::new)
        .ok_or(Refused::MlDsa)
}

#[inline(never)]
fn decode_ml_dsa_key(key: &[u8]) -> Result<Box<MlDsaKey<MlDsa65>>, Refused> {
    let key = key.try_into().map_err(|_| Refused::MlDsa)?;
    Ok(Box::new(MlDsaKey::decode(key)))
}

#[inline(never)]
fn verify_ml_dsa(
    key: &MlDsaKey<MlDsa65>,
    message: &[u8],
    signature: &MlDsaSignature<MlDsa65>,
) -> Result<(), Refused> {
    if key.verify_with_context(message, b"", signature) {
        Ok(())
    } else {
        Err(Refused::MlDsa)
    }
}

/// Check the phone's P-256 signature.
pub fn check_p256(key: &[u8], message: &[u8], signature: &[u8]) -> Result<(), Refused> {
    let key = P256Key::from_sec1_bytes(key).map_err(|_| Refused::P256)?;
    let signature = P256Signature::from_slice(signature).map_err(|_| Refused::P256)?;
    key.verify(message, &signature).map_err(|_| Refused::P256)
}
