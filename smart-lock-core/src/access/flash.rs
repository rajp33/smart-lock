//! Records in raw flash that survive a power loss at any moment.
//!
//! Every slot has two sectors. A new record goes into the sector that isn't in
//! use, and counts only once its header is complete, which is written last.

use alloc::vec;
use alloc::vec::Vec;

use embedded_storage::nor_flash::NorFlash;
use sha2::{Digest, Sha256};

use super::storage::{RecordStore, StoreError};

const MAGIC: [u8; 4] = *b"SLR1";
const SECTOR: usize = 4_096;
const HEADER: usize = 32;
/// Magic, number, length and body check come before the header's own check.
const HEADER_CHECKED: usize = 28;
/// Longest record that fits.
pub const MAX_RECORD_LEN: usize = SECTOR - HEADER;

/// Flash bytes needed for a number of slots.
pub const fn size_for(slots: usize) -> usize {
    slots * 2 * SECTOR
}

/// Numbered slots in a part of the flash that nothing else uses.
pub struct FlashRecords<F> {
    flash: F,
}

/// What a sector with a complete header holds.
#[derive(Clone, Copy)]
struct Header {
    /// 0 or 1: the sector of the slot.
    sector: u32,
    /// Higher is newer.
    number: u32,
    len: usize,
    body_check: [u8; 16],
}

fn check<const N: usize>(bytes: &[u8]) -> [u8; N] {
    let hash = Sha256::digest(bytes);
    core::array::from_fn(|at| hash[at])
}

impl<F: NorFlash> FlashRecords<F> {
    const FITS: () = assert!(
        SECTOR.is_multiple_of(F::ERASE_SIZE)
            && HEADER.is_multiple_of(F::WRITE_SIZE)
            && HEADER.is_multiple_of(F::READ_SIZE)
    );

    /// Use `flash`, which must have at least [`size_for`] all slots.
    pub const fn new(flash: F) -> Self {
        let () = Self::FITS;
        Self { flash }
    }

    fn address(&self, slot: u8, sector: u32) -> Result<u32, StoreError> {
        let address = (u32::from(slot) * 2 + sector) * SECTOR as u32;
        if address as usize + SECTOR > self.flash.capacity() {
            return Err(StoreError::Unavailable);
        }
        Ok(address)
    }

    /// Read a sector's header. `None` if the sector is empty, or if a power
    /// loss stopped it from being completed.
    fn header(&mut self, slot: u8, sector: u32) -> Result<Option<Header>, StoreError> {
        let address = self.address(slot, sector)?;
        let mut bytes = [0; HEADER];
        self.flash
            .read(address, &mut bytes)
            .map_err(|_| StoreError::Unavailable)?;
        let (checked, own_check) = bytes.split_at(HEADER_CHECKED);
        if checked[..4] != MAGIC || own_check != check::<4>(checked) {
            return Ok(None);
        }
        let word = |at: usize| u32::from_le_bytes(core::array::from_fn(|i| checked[at + i]));
        let len = word(8) as usize;
        if len > MAX_RECORD_LEN {
            return Ok(None);
        }
        Ok(Some(Header {
            sector,
            number: word(4),
            len,
            body_check: core::array::from_fn(|i| checked[12 + i]),
        }))
    }

    /// The header of the record that counts.
    fn newest(&mut self, slot: u8) -> Result<Option<Header>, StoreError> {
        let headers = [self.header(slot, 0)?, self.header(slot, 1)?];
        Ok(headers.into_iter().flatten().max_by_key(|h| h.number))
    }

    fn body(&mut self, slot: u8, header: &Header) -> Result<Vec<u8>, StoreError> {
        let address = self.address(slot, header.sector)? + HEADER as u32;
        let mut body = vec![0; header.len.next_multiple_of(F::WRITE_SIZE.max(F::READ_SIZE))];
        self.flash
            .read(address, &mut body)
            .map_err(|_| StoreError::Unavailable)?;
        body.truncate(header.len);
        // The header came last, so this is damage and not a power loss. The
        // older record must not come back: it could hold a removed phone.
        if check::<16>(&body) != header.body_check {
            return Err(StoreError::Damaged);
        }
        Ok(body)
    }

    fn wipe(&mut self, slot: u8, sector: u32) -> Result<(), StoreError> {
        let address = self.address(slot, sector)?;
        self.flash
            .erase(address, address + SECTOR as u32)
            .map_err(|_| StoreError::Unavailable)
    }

    /// Write a record into the free sector. Returns the other one.
    fn replace(&mut self, slot: u8, record: &[u8]) -> Result<u32, StoreError> {
        if record.len() > MAX_RECORD_LEN {
            return Err(StoreError::Unavailable);
        }
        let (sector, number) = match self.newest(slot)? {
            Some(newest) => (1 - newest.sector, newest.number.saturating_add(1)),
            None => (0, 1),
        };
        self.wipe(slot, sector)?;

        let mut header = [0; HEADER];
        header[..4].copy_from_slice(&MAGIC);
        header[4..8].copy_from_slice(&number.to_le_bytes());
        header[8..12].copy_from_slice(&(record.len() as u32).to_le_bytes());
        header[12..HEADER_CHECKED].copy_from_slice(&check::<16>(record));
        let own_check: [u8; 4] = check(&header[..HEADER_CHECKED]);
        header[HEADER_CHECKED..].copy_from_slice(&own_check);

        let address = self.address(slot, sector)?;
        let mut body = Vec::with_capacity(record.len().next_multiple_of(F::WRITE_SIZE));
        body.extend_from_slice(record);
        body.resize(record.len().next_multiple_of(F::WRITE_SIZE), 0xFF);
        self.flash
            .write(address + HEADER as u32, &body)
            .and_then(|()| self.flash.write(address, &header))
            .map_err(|_| StoreError::Unavailable)?;

        match self.newest(slot)? {
            Some(saved) if saved.sector == sector && self.body(slot, &saved)? == record => {
                Ok(1 - sector)
            }
            Some(_) | None => Err(StoreError::Unavailable),
        }
    }
}

impl<F: NorFlash> RecordStore for FlashRecords<F> {
    fn read(&mut self, slot: u8) -> Result<Option<Vec<u8>>, StoreError> {
        match self.newest(slot)? {
            Some(header) if header.len > 0 => self.body(slot, &header).map(Some),
            // An erased slot is an empty record.
            Some(_) | None => Ok(None),
        }
    }

    fn write(&mut self, slot: u8, record: &[u8]) -> Result<(), StoreError> {
        self.replace(slot, record).map(|_| ())
    }

    fn erase(&mut self, slot: u8) -> Result<(), StoreError> {
        if self.newest(slot)?.is_none() {
            return Ok(());
        }
        let old = self.replace(slot, &[])?;
        // The slot already counts as empty. This removes what was in it.
        self.wipe(slot, old)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_storage::nor_flash::{ErrorType, NorFlashError, NorFlashErrorKind, ReadNorFlash};
    use proptest::prelude::*;

    /// Flash that can only clear bits, and can lose power halfway a step.
    struct TestFlash {
        bytes: Vec<u8>,
        /// Bytes that can still be written or erased.
        power: usize,
    }

    #[derive(Debug)]
    struct Off;

    impl NorFlashError for Off {
        fn kind(&self) -> NorFlashErrorKind {
            NorFlashErrorKind::Other
        }
    }

    impl ErrorType for TestFlash {
        type Error = Off;
    }

    impl TestFlash {
        fn change(
            &mut self,
            from: usize,
            to: usize,
            new: impl Fn(usize, u8) -> u8,
        ) -> Result<(), Off> {
            for at in from..to {
                self.power = self.power.checked_sub(1).ok_or(Off)?;
                self.bytes[at] = new(at - from, self.bytes[at]);
            }
            Ok(())
        }
    }

    impl ReadNorFlash for TestFlash {
        const READ_SIZE: usize = 1;
        fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Off> {
            let at = offset as usize;
            bytes.copy_from_slice(&self.bytes[at..at + bytes.len()]);
            Ok(())
        }
        fn capacity(&self) -> usize {
            self.bytes.len()
        }
    }

    impl NorFlash for TestFlash {
        const WRITE_SIZE: usize = 4;
        const ERASE_SIZE: usize = SECTOR;
        fn erase(&mut self, from: u32, to: u32) -> Result<(), Off> {
            self.change(from as usize, to as usize, |_, _| 0xFF)
        }
        fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Off> {
            assert!(offset.is_multiple_of(4) && bytes.len().is_multiple_of(4));
            let at = offset as usize;
            self.change(at, at + bytes.len(), |i, old| old & bytes[i])
        }
    }

    const PLENTY: usize = usize::MAX;

    fn records(slots: usize) -> FlashRecords<TestFlash> {
        FlashRecords::new(TestFlash {
            bytes: vec![0xA5; size_for(slots)],
            power: PLENTY,
        })
    }

    #[test]
    fn test_records_are_replaced_and_erased() {
        let mut records = records(2);
        assert_eq!(records.read(0), Ok(None));
        for round in 0..5u8 {
            let record = vec![round; 2_201 + usize::from(round)];
            records.write(0, &record).unwrap();
            records.write(1, &[round]).unwrap();
            assert_eq!(records.read(0), Ok(Some(record)));
            assert_eq!(records.read(1), Ok(Some(vec![round])));
        }
        records.erase(0).unwrap();
        assert_eq!(records.read(0), Ok(None));
        assert_eq!(records.read(1), Ok(Some(vec![4])));
        records.write(0, &[9]).unwrap();
        assert_eq!(records.read(0), Ok(Some(vec![9])));
    }

    #[test]
    fn test_erased_record_leaves_nothing_behind() {
        let mut records = records(1);
        records.write(0, &[0x11; 40]).unwrap();
        records.write(0, &[0x22; 40]).unwrap();
        records.erase(0).unwrap();
        let left = &records.flash.bytes;
        assert!(!left.windows(8).any(|w| w == [0x11; 8] || w == [0x22; 8]));
    }

    #[test]
    fn test_too_long_or_unknown_slot_is_refused() {
        let mut records = records(1);
        let longest = vec![1; MAX_RECORD_LEN];
        records.write(0, &longest).unwrap();
        assert_eq!(records.read(0), Ok(Some(longest)));
        let too_long = vec![1; MAX_RECORD_LEN + 1];
        assert_eq!(records.write(0, &too_long), Err(StoreError::Unavailable));
        assert_eq!(records.write(1, &[1]), Err(StoreError::Unavailable));
    }

    #[test]
    fn test_damaged_record_does_not_bring_back_the_old_one() {
        let mut records = records(1);
        records.write(0, b"old phone").unwrap();
        records.write(0, b"new phone").unwrap();
        let newest = records.newest(0).unwrap().unwrap();
        records.flash.bytes[newest.sector as usize * SECTOR + HEADER] ^= 1;
        assert_eq!(records.read(0), Err(StoreError::Damaged));
        records.write(0, b"replaced").unwrap();
        assert_eq!(records.read(0), Ok(Some(b"replaced".to_vec())));
    }

    #[test]
    fn test_power_loss_leaves_the_old_or_the_new_record() {
        let old = vec![0x5A; 100];
        let new = vec![0xC3; 120];
        // Every byte of a replacement: one erase, the body and the header.
        for power in 0..=SECTOR + 120 + HEADER {
            let mut records = records(1);
            records.write(0, &old).unwrap();
            records.flash.power = power;
            let saved = records.write(0, &new).is_ok();
            records.flash.power = PLENTY;
            let found = records.read(0).unwrap().unwrap();
            assert_eq!(found, if saved { &new[..] } else { &old[..] }, "{power}");
            // The lock can carry on from there.
            records.write(0, b"next").unwrap();
            assert_eq!(records.read(0), Ok(Some(b"next".to_vec())));
        }
    }

    #[test]
    fn test_power_loss_while_erasing_leaves_the_record_or_nothing() {
        for power in 0..=2 * SECTOR + HEADER {
            let mut records = records(1);
            records.write(0, b"phone").unwrap();
            records.flash.power = power;
            let erased = records.erase(0).is_ok();
            records.flash.power = PLENTY;
            match records.read(0) {
                Ok(None) => {}
                Ok(Some(record)) => assert!(!erased && record == b"phone"),
                Err(error) => panic!("{error:?} at {power}"),
            }
        }
    }

    proptest! {
        #[test]
        fn test_random_flash_never_panics(
            bytes in proptest::collection::vec(any::<u8>(), size_for(1)),
        ) {
            let mut records = FlashRecords::new(TestFlash { bytes, power: PLENTY });
            prop_assert_eq!(records.read(0), Ok(None));
        }
    }
}
