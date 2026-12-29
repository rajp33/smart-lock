//! The chip's true random numbers, in the form the shared lock code expects.

use esp_hal::rng::Trng;
use rand_core::{CryptoRng, Error, RngCore};

/// True random numbers.
///
/// Works only while the chip's `TrngSource` is kept, which is from start-up on.
/// Without it this stops the firmware, instead of making weak keys.
#[derive(Clone, Default)]
pub struct ChipRng;

impl RngCore for ChipRng {
    fn next_u32(&mut self) -> u32 {
        Trng::try_new().expect("random source is running").random()
    }

    fn next_u64(&mut self) -> u64 {
        rand_core::impls::next_u64_via_u32(self)
    }

    fn fill_bytes(&mut self, bytes: &mut [u8]) {
        Trng::try_new()
            .expect("random source is running")
            .read(bytes);
    }

    fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), Error> {
        self.fill_bytes(bytes);
        Ok(())
    }
}

impl CryptoRng for ChipRng {}
