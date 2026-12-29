//! Qorvo's DW3000 UWB radio on SPI, as a virtual part.
//!
//! It is there, resets and keeps what is written to its registers, which is
//! all the firmware uses so far. It has no radio yet: README.md lists what is
//! left out.

use esp_part::prelude::*;
use std::collections::BTreeMap;

const DEVICE_ID: u32 = 0xDECA_0302;
/// The status after a reset: ready for SPI, and running on the slow clock.
const STATUS_AFTER_RESET: u32 = 1 << 23 | 1 << 24;

/// Registers by file and offset.
const DEV_ID: (u8, u16) = (0x00, 0x00);
const SYS_STATUS: (u8, u16) = (0x00, 0x44);

/// Where the current SPI transaction is, from chip select low to high.
#[derive(Clone, Copy)]
enum Transaction {
    Start,
    /// The first byte of a two-byte header has arrived.
    LongHeader {
        write: bool,
        file: u8,
        offset_high: u16,
    },
    Data {
        write: bool,
        file: u8,
        offset: u16,
    },
    /// A fast command, or a masked write. Neither does anything here.
    Ignored,
}

struct Dw3000 {
    config: PartConfig,
    transaction: Transaction,
    /// Written bytes. All others read as zero.
    registers: BTreeMap<(u8, u16), u8>,
    in_reset: bool,
    resets: u32,
}

impl Default for Dw3000 {
    fn default() -> Self {
        let mut part = Self {
            config: PartConfig::default(),
            transaction: Transaction::Start,
            registers: BTreeMap::new(),
            in_reset: false,
            resets: 0,
        };
        part.reset();
        part
    }
}

impl Dw3000 {
    fn pin(&self, name: &str) -> Option<u32> {
        self.config.pins.get(name).copied()
    }

    /// The level of one of the part's own pins. An unconnected one is high.
    fn is_high(&self, name: &str, levels: u64) -> bool {
        self.pin(name)
            .and_then(|pin| levels.checked_shr(pin))
            .is_none_or(|level| level & 1 != 0)
    }

    fn reset(&mut self) {
        self.registers.clear();
        self.transaction = Transaction::Start;
        for ((file, offset), value) in [(DEV_ID, DEVICE_ID), (SYS_STATUS, STATUS_AFTER_RESET)] {
            for (at, byte) in (offset..).zip(value.to_le_bytes()) {
                self.registers.insert((file, at), byte);
            }
        }
    }

    fn write(&mut self, file: u8, offset: u16, byte: u8) {
        let register = self.registers.entry((file, offset)).or_default();
        match (file, offset) {
            (0x00, 0x00..=0x03) => {}
            // Writing a one clears that event.
            (0x00, 0x44..=0x49) => *register &= !byte,
            _ => *register = byte,
        }
    }

    /// One byte in, one byte out.
    fn clock(&mut self, byte: u8) -> u8 {
        let write = byte & 0x80 != 0;
        let file = byte >> 1 & 0x1F;
        let (next, out) = match self.transaction {
            Transaction::Start if byte & 0x40 != 0 => {
                let offset_high = u16::from(byte & 1) << 6;
                (
                    Transaction::LongHeader {
                        write,
                        file,
                        offset_high,
                    },
                    0,
                )
            }
            Transaction::Start if write && byte & 1 != 0 => (Transaction::Ignored, 0),
            Transaction::Start => (
                Transaction::Data {
                    write,
                    file,
                    offset: 0,
                },
                0,
            ),
            Transaction::LongHeader {
                write,
                file,
                offset_high,
            } if byte & 0b11 == 0 => {
                let offset = offset_high | u16::from(byte >> 2);
                (
                    Transaction::Data {
                        write,
                        file,
                        offset,
                    },
                    0,
                )
            }
            Transaction::LongHeader { .. } | Transaction::Ignored => (Transaction::Ignored, 0),
            Transaction::Data {
                write,
                file,
                offset,
            } => {
                let out = if write {
                    self.write(file, offset, byte);
                    0
                } else {
                    self.registers.get(&(file, offset)).copied().unwrap_or(0)
                };
                let offset = offset.wrapping_add(1);
                (
                    Transaction::Data {
                        write,
                        file,
                        offset,
                    },
                    out,
                )
            }
        };
        self.transaction = next;
        out
    }
}

impl Device for Dw3000 {
    const NAME: &'static str = "dw3000";
    const ON_BUS: bool = true;

    fn configure(&mut self, config: &PartConfig) {
        self.config = config.clone();
    }

    fn claims(&self) -> Vec<Claim> {
        let spi = SpiClaim {
            cs_pin: self.pin("CS"),
            clk_pin: self.pin("SCK"),
            mosi_pin: self.pin("MOSI"),
            miso_pin: self.pin("MISO"),
            ..Default::default()
        };
        // Both are plain outputs to the emulator, so ask for their edges.
        let watched = ["CS", "RST"].map(|name| self.pin(name).and_then(watches_pin));
        let spi = Claim {
            what: Some(claim::What::Spi(spi)),
        };
        std::iter::once(spi)
            .chain(watched.into_iter().flatten())
            .collect()
    }

    fn on_pins(&mut self, levels: u64, _now_ns: u64) {
        if self.is_high("CS", levels) {
            self.transaction = Transaction::Start;
        }
        let in_reset = !self.is_high("RST", levels);
        if in_reset && !self.in_reset {
            self.reset();
            self.resets += 1;
        }
        self.in_reset = in_reset;
    }

    fn on_bus(&mut self, request: &BusRequest) -> Option<BusReply> {
        let Some(bus_request::Op::Spi(spi)) = &request.op else {
            return None;
        };
        let silent = self.in_reset;
        let clocked = spi.tx.len().max(spi.rx_len as usize);
        let mut data = Vec::new();
        if !silent {
            for at in 0..clocked {
                data.push(self.clock(spi.tx.get(at).copied().unwrap_or(0)));
            }
        }
        data.truncate(spi.rx_len as usize);
        (spi.rx_len > 0).then(|| BusReply {
            correlation_id: request.correlation_id,
            op: BusOp::Spi as i32,
            ack: !silent,
            data,
        })
    }

    fn state(&self) -> Option<State> {
        Some(
            State::new()
                .set("in-reset", self.in_reset)
                .set("resets", self.resets),
        )
    }
}

esp_part::export_part!(Dw3000, buffer = 2048);

#[cfg(test)]
mod tests {
    use super::*;
    use core::convert::Infallible;
    use dw3000_ng::ll;
    use embedded_hal::spi::{ErrorType, Operation, SpiDevice};

    const CS: u64 = 1 << 7;
    const RST: u64 = 1 << 8;

    fn wired() -> Dw3000 {
        let mut part = Dw3000::default();
        part.configure(&PartConfig {
            pins: [("CS".to_string(), 7), ("RST".to_string(), 8)].into(),
            ..Default::default()
        });
        part.on_pins(CS | RST, 0);
        part
    }

    fn transfer(part: &mut Dw3000, tx: &[u8]) -> BusReply {
        let spi = SpiTransfer {
            tx: tx.to_vec(),
            rx_len: tx.len() as u32,
            ..Default::default()
        };
        part.on_bus(&BusRequest {
            correlation_id: 0,
            op: Some(bus_request::Op::Spi(spi)),
        })
        .expect("a read is answered")
    }

    /// Connects a driver to the part.
    struct Wire<'a>(&'a mut Dw3000);

    impl ErrorType for Wire<'_> {
        type Error = Infallible;
    }

    impl SpiDevice for Wire<'_> {
        fn transaction(&mut self, operations: &mut [Operation<'_, u8>]) -> Result<(), Infallible> {
            self.0.on_pins(RST, 0);
            for operation in operations {
                match operation {
                    Operation::Write(bytes) => {
                        transfer(self.0, bytes);
                    }
                    Operation::TransferInPlace(bytes) => {
                        let data = transfer(self.0, bytes).data;
                        bytes.copy_from_slice(&data);
                    }
                    other => panic!("unexpected {other:?}"),
                }
            }
            self.0.on_pins(CS | RST, 0);
            Ok(())
        }
    }

    #[test]
    fn test_header_and_data_can_be_separate_transfers() {
        let mut part = wired();
        for _ in 0..2 {
            part.on_pins(RST, 0);
            transfer(&mut part, &[0x00]);
            assert_eq!(transfer(&mut part, &[0; 4]).data, DEVICE_ID.to_le_bytes());
            part.on_pins(CS | RST, 0);
        }
    }

    #[test]
    fn test_driver_starts_the_chip() {
        let mut part = wired();
        assert!(dw3000_ng::DW3000::new(Wire(&mut part)).init().is_ok());
    }

    #[test]
    fn test_driver_reads_back_what_it_wrote() {
        let mut part = wired();
        let mut driver = ll::DW3000::new(Wire(&mut part));
        driver
            .eui()
            .write(|w| w.value(0x1122_3344_5566_7788))
            .unwrap();
        assert_eq!(driver.eui().read().unwrap().value(), 0x1122_3344_5566_7788);
        assert_eq!(driver.dev_id().read().unwrap().ridtag(), 0xDECA);
    }

    #[test]
    fn test_writing_a_one_clears_a_status_bit() {
        let mut part = wired();
        let mut driver = ll::DW3000::new(Wire(&mut part));
        driver.sys_status().write(|w| w.rcinit(1)).unwrap();
        let status = driver.sys_status().read().unwrap();
        assert_eq!((status.rcinit(), status.spirdy()), (0, 1));
    }

    #[test]
    fn test_reset_silences_the_chip_and_forgets_its_settings() {
        let mut part = wired();
        ll::DW3000::new(Wire(&mut part))
            .eui()
            .write(|w| w.value(5))
            .unwrap();
        part.on_pins(0, 0);
        assert!(!transfer(&mut part, &[0x00]).ack);
        part.on_pins(CS | RST, 0);
        assert_eq!(
            ll::DW3000::new(Wire(&mut part))
                .eui()
                .read()
                .unwrap()
                .value(),
            0
        );
        assert_eq!(part.resets, 1);
    }
}
