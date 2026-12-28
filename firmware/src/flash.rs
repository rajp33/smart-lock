//! The flash chip, shared by the parts of the firmware that save something.
//!
//! Only tasks of the main thread use it, one short operation at a time.

use core::cell::RefCell;

use defmt::error;
use embedded_storage::nor_flash::{ErrorType, MultiwriteNorFlash, NorFlash, ReadNorFlash};
use esp_bootloader_esp_idf::partitions::{
    Error, PARTITION_TABLE_MAX_LEN, PartitionEntry, read_partition_table,
};
use esp_hal::Blocking;
use esp_hal::flash::Flash;
use esp_hal::peripherals::FLASH;
use static_cell::StaticCell;

/// The partition with Matter's homes and setup code.
pub const MATTER: &str = "nvs";
/// The partition with the lock's keys and its phones. See `partitions.csv`.
pub const PHONES: &str = "phones";

static SHARED: StaticCell<RefCell<Flash<'static, Blocking>>> = StaticCell::new();

/// The whole flash chip.
#[derive(Clone, Copy)]
pub struct SharedFlash(&'static RefCell<Flash<'static, Blocking>>);

impl SharedFlash {
    /// Take the flash chip. Call this once.
    pub fn new(flash: FLASH<'static>) -> Option<Self> {
        match Flash::new(flash, Default::default()) {
            Ok(flash) => Some(Self(SHARED.init(RefCell::new(flash)))),
            Err(reason) => {
                error!("Flash doesn't work: {}", defmt::Debug2Format(&reason));
                None
            }
        }
    }

    /// Open the partition with this name.
    #[allow(
        clippy::large_stack_frames,
        reason = "holds the partition table, only at start-up"
    )]
    pub fn partition(self, name: &str) -> Option<Partition> {
        let mut buf = [0; PARTITION_TABLE_MAX_LEN];
        let mut flash = self.0.borrow_mut();
        let entry = read_partition_table(&mut flash, &mut buf)
            .ok()?
            .iter()
            .find(|entry| entry.label_as_str() == name);
        if entry.is_none() {
            error!(
                "Flash has no \"{}\" partition. Install the firmware with partitions.csv",
                name
            );
        }
        Some(Partition {
            flash: self,
            entry: entry?,
        })
    }
}

/// One partition. Offsets start at its first byte.
pub struct Partition {
    flash: SharedFlash,
    entry: PartitionEntry,
}

impl ErrorType for Partition {
    type Error = Error;
}

impl ReadNorFlash for Partition {
    const READ_SIZE: usize = 1;

    fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Error> {
        self.entry
            .as_flash_region(&mut self.flash.0.borrow_mut())?
            .read(offset, bytes)
    }

    fn capacity(&self) -> usize {
        self.entry.len() as usize
    }
}

impl NorFlash for Partition {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = 4096;

    fn erase(&mut self, from: u32, to: u32) -> Result<(), Error> {
        self.entry
            .as_flash_region(&mut self.flash.0.borrow_mut())?
            .erase(from, to)
    }

    fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Error> {
        self.entry
            .as_flash_region(&mut self.flash.0.borrow_mut())?
            .write(offset, bytes)
    }
}

impl MultiwriteNorFlash for Partition {}
