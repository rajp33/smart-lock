//! NXP's PN532 NFC reader on I2C, as a virtual part, with a card to hold to it.
//!
//! It answers the commands the firmware uses. Like the real one, it says
//! nothing at all while it waits for a card, unless RFConfiguration limits how
//! often it tries. Based on NXP's user manual UM0701-02.

use esp_part::prelude::*;
use std::collections::VecDeque;

const ADDRESS: u32 = 0x24;
const HOST_TO_PN532: u8 = 0xD4;
const PN532_TO_HOST: u8 = 0xD5;

const GET_FIRMWARE_VERSION: u8 = 0x02;
const SAM_CONFIGURATION: u8 = 0x14;
const RF_CONFIGURATION: u8 = 0x32;
const IN_LIST_PASSIVE_TARGET: u8 = 0x4A;

/// The RFConfiguration item with the numbers of retries.
const MAX_RETRIES: u8 = 0x05;
const RETRY_FOREVER: u8 = 0xFF;

const ACK: [u8; 6] = [0x00, 0x00, 0xFF, 0x00, 0xFF, 0x00];
const SYNTAX_ERROR: [u8; 8] = [0x00, 0x00, 0xFF, 0x01, 0xFF, 0x7F, 0x81, 0x00];

/// The UID of the card that `card` holds to the reader.
const DEFAULT_UID: [u8; 7] = [0x04, 0xA1, 0xB2, 0xC3, 0xD4, 0xE5, 0xF6];

struct Pn532 {
    scl: Option<u32>,
    sda: Option<u32>,
    /// The UID of the card in the field.
    card: Option<Vec<u8>>,
    waiting_for_card: bool,
    retries: u8,
    /// Frames the host hasn't read yet.
    outbox: VecDeque<Vec<u8>>,
    /// The rest of the frame that a read has started.
    reading: VecDeque<u8>,
}

impl Default for Pn532 {
    fn default() -> Self {
        Self {
            scl: None,
            sda: None,
            card: None,
            waiting_for_card: false,
            retries: RETRY_FOREVER,
            outbox: VecDeque::new(),
            reading: VecDeque::new(),
        }
    }
}

/// Wrap `data` into a frame, from the preamble to the postamble.
fn frame(data: &[u8]) -> Vec<u8> {
    let length = data.len() as u8;
    let sum = data.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    let mut frame = vec![0x00, 0x00, 0xFF, length, length.wrapping_neg()];
    frame.extend(data);
    frame.extend([sum.wrapping_neg(), 0x00]);
    frame
}

/// The data in a frame from the host, or `None` if the frame is damaged.
fn unframe(bytes: &[u8]) -> Option<&[u8]> {
    let [0x00, 0x00, 0xFF, length, check, rest @ ..] = bytes else {
        return None;
    };
    let data = rest.get(..usize::from(*length))?;
    let sum = data.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    let intact = length.wrapping_add(*check) == 0
        && sum.wrapping_add(*rest.get(data.len())?) == 0
        && !data.is_empty();
    intact.then_some(data)
}

/// An even number of hex digits, as bytes.
fn parse_uid(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<u32>> = text.chars().map(|digit| digit.to_digit(16)).collect();
    let digits = digits.filter(|digits| matches!(digits.len(), 8 | 14))?;
    Some(
        digits
            .chunks(2)
            .map(|pair| (pair[0] * 16 + pair[1]) as u8)
            .collect(),
    )
}

impl Pn532 {
    fn reply(&mut self, data: &[u8]) {
        let data = [&[PN532_TO_HOST], data].concat();
        self.outbox.push_back(frame(&data));
    }

    fn receive(&mut self, bytes: &[u8]) {
        // The real one ignores a damaged frame. The byte that wakes it is one too.
        let Some(data) = unframe(bytes) else { return };
        // A new command ends the one before it.
        self.outbox.clear();
        self.waiting_for_card = false;
        self.outbox.push_back(ACK.to_vec());
        match *data {
            [HOST_TO_PN532, GET_FIRMWARE_VERSION] => {
                self.reply(&[GET_FIRMWARE_VERSION + 1, 0x32, 0x01, 0x06, 0x07]);
            }
            [HOST_TO_PN532, SAM_CONFIGURATION, _, ..] => self.reply(&[SAM_CONFIGURATION + 1]),
            [HOST_TO_PN532, RF_CONFIGURATION, item, ref settings @ ..] => {
                if let (MAX_RETRIES, [_, _, retries]) = (item, settings) {
                    self.retries = *retries;
                }
                self.reply(&[RF_CONFIGURATION + 1]);
            }
            // One or two cards at 106 kbit/s, type A.
            [HOST_TO_PN532, IN_LIST_PASSIVE_TARGET, 1 | 2, 0x00, ..] => {
                self.waiting_for_card = true;
                self.look_for_card();
            }
            _ => self.outbox.push_back(SYNTAX_ERROR.to_vec()),
        }
    }

    fn look_for_card(&mut self) {
        if !self.waiting_for_card {
            return;
        }
        let answer = match &self.card {
            Some(uid) => {
                // One card, number 1. The first byte pair tells the length of the UID.
                let sens_res = if uid.len() == 7 { 0x44 } else { 0x04 };
                let head = [IN_LIST_PASSIVE_TARGET + 1, 1, 1, 0x00, sens_res, 0x00];
                [&head[..], &[uid.len() as u8], uid].concat()
            }
            None if self.retries == RETRY_FOREVER => return,
            None => vec![IN_LIST_PASSIVE_TARGET + 1, 0],
        };
        self.waiting_for_card = false;
        self.reply(&answer);
    }

    /// Every read starts with a status byte, then the frame if one is ready.
    /// Reading only the status leaves the frame for the next read.
    fn read(&mut self, length: usize, continues: bool) -> Vec<u8> {
        if !continues {
            self.reading = match self.outbox.front() {
                Some(frame) => std::iter::once(0x01).chain(frame.iter().copied()).collect(),
                None => VecDeque::from([0x00]),
            };
        }
        if !continues && length > 1 {
            self.outbox.pop_front();
        }
        (0..length)
            .map(|_| self.reading.pop_front().unwrap_or(0x00))
            .collect()
    }
}

impl Device for Pn532 {
    const NAME: &'static str = "pn532";
    const ON_BUS: bool = true;

    fn configure(&mut self, config: &PartConfig) {
        self.scl = config.pins.get("SCL").copied();
        self.sda = config.pins.get("SDA").copied();
    }

    fn claims(&self) -> Vec<Claim> {
        let i2c = I2cClaim {
            addr: ADDRESS,
            scl_pin: self.scl,
            sda_pin: self.sda,
        };
        vec![Claim {
            what: Some(claim::What::I2c(i2c)),
        }]
    }

    fn on_bus(&mut self, request: &BusRequest) -> Option<BusReply> {
        let Some(bus_request::Op::I2c(i2c)) = &request.op else {
            return None;
        };
        if !i2c.write.is_empty() {
            self.receive(&i2c.write);
        }
        let data = match i2c.read_len {
            0 => Vec::new(),
            length => self.read(length as usize, i2c.continues),
        };
        Some(BusReply {
            correlation_id: request.correlation_id,
            op: BusOp::I2c as i32,
            ack: true,
            data,
        })
    }

    fn on_input(&mut self, name: &str) {
        match name {
            "card" => self.card = Some(DEFAULT_UID.to_vec()),
            "remove" => self.card = None,
            _ => {
                if let Some(uid) = name.strip_prefix("card:").and_then(parse_uid) {
                    self.card = Some(uid);
                }
            }
        }
        self.look_for_card();
    }

    fn state(&self) -> Option<State> {
        let card = match &self.card {
            Some(uid) => uid.iter().map(|byte| format!("{byte:02x}")).collect(),
            None => "none".to_string(),
        };
        Some(
            State::new()
                .set("card", card)
                .set("waiting", self.waiting_for_card),
        )
    }
}

esp_part::export_part!(Pn532, buffer = 512);

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: [u8; 3] = [IN_LIST_PASSIVE_TARGET, 1, 0];

    fn send(part: &mut Pn532, command: &[u8]) {
        part.receive(&frame(&[&[HOST_TO_PN532], command].concat()));
        assert_eq!(part.read(1, false), [1]);
        assert_eq!(part.read(7, false), [&[1], &ACK[..]].concat());
    }

    /// The data of the next frame, or `None` while there is none.
    fn answer(part: &mut Pn532) -> Option<Vec<u8>> {
        if part.read(1, false) == [0] {
            return None;
        }
        let bytes = part.read(40, false);
        Some(unframe(&bytes[1..]).expect("a sound frame").to_vec())
    }

    #[test]
    fn test_version_command_is_framed_like_in_the_manual() {
        let mut part = Pn532::default();
        send(&mut part, &[GET_FIRMWARE_VERSION]);
        let expected = [0, 0, 0xFF, 6, 0xFA, 0xD5, 3, 0x32, 1, 6, 7, 0xE8, 0];
        assert_eq!(part.read(14, false)[1..], expected);
    }

    #[test]
    fn test_no_answer_until_a_card_arrives() {
        let mut part = Pn532::default();
        send(&mut part, &LIST);
        assert_eq!(answer(&mut part), None);
        part.on_input("card:04a1b2c3");
        let expected = [0xD5, 0x4B, 1, 1, 0, 4, 0, 4, 4, 0xA1, 0xB2, 0xC3];
        assert_eq!(answer(&mut part), Some(expected.to_vec()));
    }

    #[test]
    fn test_limited_retries_report_no_card() {
        let mut part = Pn532::default();
        send(
            &mut part,
            &[RF_CONFIGURATION, MAX_RETRIES, 0xFF, 0x01, 0x02],
        );
        assert_eq!(answer(&mut part), Some(vec![0xD5, 0x33]));
        send(&mut part, &LIST);
        assert_eq!(answer(&mut part), Some(vec![0xD5, 0x4B, 0]));
    }

    #[test]
    fn test_new_command_ends_the_one_before() {
        let mut part = Pn532::default();
        send(&mut part, &LIST);
        send(&mut part, &[SAM_CONFIGURATION, 1, 0, 0]);
        part.on_input("card");
        assert_eq!(answer(&mut part), Some(vec![0xD5, 0x15]));
        assert_eq!(answer(&mut part), None);
    }

    #[test]
    fn test_damaged_frame_is_ignored() {
        let mut part = Pn532::default();
        let mut bytes = frame(&[HOST_TO_PN532, GET_FIRMWARE_VERSION]);
        bytes[6] ^= 1;
        part.receive(&bytes);
        assert_eq!(answer(&mut part), None);
    }

    #[test]
    fn test_split_read_goes_on_where_it_stopped() {
        let mut part = Pn532::default();
        send(&mut part, &[SAM_CONFIGURATION, 1, 0, 0]);
        let mut bytes = part.read(4, false);
        bytes.extend(part.read(6, true));
        assert_eq!(unframe(&bytes[1..]), Some(&[0xD5, 0x15][..]));
        assert_eq!(answer(&mut part), None);
    }
}
