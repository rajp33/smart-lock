//! ML-KEM-768 for the handshake library, with each operation in a stack frame of its own.
//!
//! The library's own wrapper does the same work, but the compiler merges it into the
//! handshake functions, so the stack space of every operation adds up.
use clatter::KeyPair;
use clatter::bytearray::{HeapArray, SensitiveByteArray};
use clatter::crypto::kem::rust_crypto_ml_kem::MlKem768 as Inner;
use clatter::error::KemResult;
use clatter::traits::{CryptoComponent, Kem, Rng};

/// ML-KEM-768 with separate stack frames.
#[derive(Clone)]
pub struct MlKem768;

impl CryptoComponent for MlKem768 {
    fn name() -> &'static str {
        Inner::name()
    }
}

impl Kem for MlKem768 {
    type SecretKey = SensitiveByteArray<HeapArray<2400>>;
    type PubKey = HeapArray<1184>;
    type Ct = HeapArray<1088>;
    type Ss = SensitiveByteArray<[u8; 32]>;

    #[inline(never)]
    fn genkey_rng<R: Rng>(rng: &mut R) -> KemResult<KeyPair<Self::PubKey, Self::SecretKey>> {
        Inner::genkey_rng(rng)
    }

    #[inline(never)]
    fn encapsulate<R: Rng>(pk: &[u8], rng: &mut R) -> KemResult<(Self::Ct, Self::Ss)> {
        Inner::encapsulate(pk, rng)
    }

    #[inline(never)]
    fn decapsulate(ct: &[u8], sk: &[u8]) -> KemResult<Self::Ss> {
        Inner::decapsulate(ct, sk)
    }
}
