#![no_std]

use core::cell::RefCell;

use acl::AclPacket;
use command::{
    opcode, Command, INFORMATIONAL_OGF, LONG_TERM_KEY_REQUEST_REPLY_OCF, READ_BD_ADDR_OCF,
    SET_ADVERTISE_ENABLE_OCF, SET_ADVERTISING_DATA_OCF, SET_EVENT_MASK_OCF, SET_SCAN_RSP_DATA_OCF,
};
use command::{LE_OGF, SET_ADVERTISING_PARAMETERS_OCF};
use embedded_io_blocking::{Read, Write};
use event::EventType;

pub mod acl;
pub mod att;
pub mod l2cap;

pub mod command;
pub mod event;

pub mod ad_structure;

pub mod attribute;
pub mod attribute_server;

#[cfg(feature = "crypto")]
pub mod crypto;
#[cfg(feature = "crypto")]
pub mod sm;

#[cfg(feature = "async")]
pub mod async_attribute_server;

#[cfg(feature = "macros")]
pub use bleps_macros::gatt;

use command::CONTROLLER_OGF;
use command::RESET_OCF;

const TIMEOUT_MILLIS: u64 = 1000;

#[derive(Debug)]
pub enum Error {
    Timeout,
    Failed(u8),
}

#[cfg(feature = "defmt")]
impl defmt::Format for Error {
    fn format(&self, fmt: defmt::Formatter) {
        match self {
            Error::Timeout => {
                defmt::write!(fmt, "Timeout")
            }
            Error::Failed(value) => {
                defmt::write!(fmt, "Failed({})", value)
            }
        }
    }
}

/// 56-bit device address in big-endian byte order used by [`DHKey::f5`] and
/// [`MacKey::f6`] functions ([Vol 3] Part H, Section 2.2.7 and 2.2.8).
#[derive(Clone, Copy, Debug)]
#[must_use]
#[repr(transparent)]
pub struct Addr(pub [u8; 7]);

impl Addr {
    /// Creates a device address from a little-endian byte array.
    #[inline]
    pub fn from_le_bytes(is_random: bool, mut v: [u8; 6]) -> Self {
        v.reverse();
        let mut a = [0; 7];
        a[0] = u8::from(is_random);
        a[1..].copy_from_slice(&v);
        Self(a)
    }
}

#[derive(Debug)]
pub enum PollResult {
    Event(EventType),
    AsyncData(AclPacket),
}

#[derive(Clone, Copy)]
pub struct Data {
    pub data: [u8; 256],
    pub len: usize,
}

impl Data {
    pub fn new(bytes: &[u8]) -> Data {
        let mut data = [0u8; 256];
        data[..bytes.len()].copy_from_slice(bytes);
        Data {
            data,
            len: bytes.len(),
        }
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.data[0..self.len]
    }

    pub fn as_slice_mut(&mut self) -> &mut [u8] {
        &mut self.data[self.len..]
    }

    pub fn set_len(&mut self, new_len: usize) {
        self.len = if new_len > self.data.len() {
            self.data.len()
        } else {
            new_len
        };
    }

    pub fn append_len(&mut self, extra_len: usize) {
        self.set_len(self.len + extra_len);
    }

    pub fn limit_len(&mut self, max_len: usize) {
        if self.len > max_len {
            self.len = max_len;
        }
    }

    pub fn subdata_from(&self, from: usize) -> Data {
        let mut data = [0u8; 256];
        let new_len = self.len - from;
        data[..new_len].copy_from_slice(&self.data[from..(from + new_len)]);
        Data { data, len: new_len }
    }

    pub fn append(&mut self, bytes: &[u8]) {
        self.data[self.len..(self.len + bytes.len())].copy_from_slice(bytes);
        self.len += bytes.len();
    }

    pub fn append_value<T: Sized + 'static>(&mut self, value: T) {
        let slice = unsafe {
            core::slice::from_raw_parts(&value as *const _ as *const _, core::mem::size_of::<T>())
        };

        #[cfg(target_endian = "little")]
        self.append(slice);

        #[cfg(target_endian = "big")]
        {
            let top = slice.len() - 1;
            for (index, byte) in slice.iter().enumerate() {
                self.set(top - index, *byte);
            }
            self.append_len(slice.len());
        }
    }

    pub fn set(&mut self, index: usize, byte: u8) {
        self.data[index] = byte;
    }

    pub fn len(&self) -> usize {
        self.len
    }
}

impl Default for Data {
    fn default() -> Self {
        Data::new(&[])
    }
}

impl core::fmt::Debug for Data {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:x?}", &self.data[..self.len]).expect("Failed to format Data");
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
pub enum AdvertisingType {
    AdvInd = 0x00,
    AdvDirectInd = 0x01,
    AdvScanInd = 0x02,
    AdvNonConnInd = 0x03,
    AdvDirectIndLowDuty = 0x04,
}

#[derive(Debug, Clone, Copy)]
pub enum OwnAddressType {
    Public = 0x00,
    Random = 0x01,
    ResolvablePrivateAddress = 0x02,
    ResolvablePrivateAddressFromIRK = 0x03,
}

#[derive(Debug, Clone, Copy)]
pub enum PeerAddressType {
    Public = 0x00,
    Random = 0x01,
}

#[derive(Debug, Clone, Copy)]
pub enum AdvertisingChannelMapBits {
    Channel37 = 0b001,
    Channel38 = 0b010,
    Channel39 = 0b100,
}

#[derive(Debug, Clone, Copy)]
pub enum AdvertisingFilterPolicy {
    All = 0x00,
    FilteredScanAllConnect = 0x01,
    AllScanFilteredConnect = 0x02,
    Filtered = 0x03,
}

#[derive(Debug, Clone, Copy)]
pub struct AdvertisingParameters {
    pub advertising_interval_min: u16,
    pub advertising_interval_max: u16,
    pub advertising_type: AdvertisingType,
    pub own_address_type: OwnAddressType,
    pub peer_address_type: PeerAddressType,
    pub peer_address: [u8; 6],
    pub advertising_channel_map: u8,
    pub filter_policy: AdvertisingFilterPolicy,
}

const PACKET_TYPE_COMMAND: u8 = 0x01;
const PACKET_TYPE_ASYNC_DATA: u8 = 0x02;
const PACKET_TYPE_EVENT: u8 = 0x04;

pub struct Ble<'a> {
    connector: &'a dyn HciConnection,
}

impl<'a> Ble<'a> {
    pub fn new(connector: &'a dyn HciConnection) -> Ble<'a> {
        Ble { connector }
    }

    pub fn init(&mut self) -> Result<(), Error>
    where
        Self: Sized,
    {
        self.cmd_reset()?;
        self.cmd_set_event_mask([0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff])?;
        Ok(())
    }

    pub fn cmd_reset(&mut self) -> Result<EventType, Error>
    where
        Self: Sized,
    {
        self.write_bytes(Command::Reset.encode().as_slice());
        self.wait_for_command_complete(CONTROLLER_OGF, RESET_OCF)?
            .check_command_completed()
    }

    pub fn cmd_set_event_mask(&mut self, events: [u8; 8]) -> Result<EventType, Error>
    where
        Self: Sized,
    {
        self.write_bytes(Command::SetEventMask { events }.encode().as_slice());
        self.wait_for_command_complete(CONTROLLER_OGF, SET_EVENT_MASK_OCF)?
            .check_command_completed()
    }

    pub fn cmd_set_le_advertising_parameters(&mut self) -> Result<EventType, Error>
    where
        Self: Sized,
    {
        self.write_bytes(Command::LeSetAdvertisingParameters.encode().as_slice());
        self.wait_for_command_complete(LE_OGF, SET_ADVERTISING_PARAMETERS_OCF)?
            .check_command_completed()
    }

    pub fn cmd_set_le_advertising_parameters_custom(
        &mut self,
        params: &AdvertisingParameters,
    ) -> Result<EventType, Error>
    where
        Self: Sized,
    {
        self.write_bytes(
            Command::LeSetAdvertisingParametersCustom(params)
                .encode()
                .as_slice(),
        );
        self.wait_for_command_complete(LE_OGF, SET_ADVERTISING_PARAMETERS_OCF)?
            .check_command_completed()
    }

    pub fn cmd_set_le_advertising_data(&mut self, data: Data) -> Result<EventType, Error>
    where
        Self: Sized,
    {
        self.write_bytes(Command::LeSetAdvertisingData { data }.encode().as_slice());
        self.wait_for_command_complete(LE_OGF, SET_ADVERTISING_DATA_OCF)?
            .check_command_completed()
    }

    pub fn cmd_set_le_scan_rsp_data(&mut self, data: Data) -> Result<EventType, Error>
    where
        Self: Sized,
    {
        self.write_bytes(Command::LeSetScanRspData { data }.encode().as_slice());
        self.wait_for_command_complete(LE_OGF, SET_SCAN_RSP_DATA_OCF)?
            .check_command_completed()
    }

    pub fn cmd_set_le_advertise_enable(&mut self, enable: bool) -> Result<EventType, Error>
    where
        Self: Sized,
    {
        self.write_bytes(Command::LeSetAdvertiseEnable(enable).encode().as_slice());
        self.wait_for_command_complete(LE_OGF, SET_ADVERTISE_ENABLE_OCF)?
            .check_command_completed()
    }

    pub fn cmd_long_term_key_request_reply(
        &mut self,
        handle: u16,
        ltk: u128,
    ) -> Result<EventType, Error>
    where
        Self: Sized,
    {
        log::trace!("before, key = {:x}, hanlde = {:x}", ltk, handle);
        self.write_bytes(
            Command::LeLongTermKeyRequestReply { handle, ltk }
                .encode()
                .as_slice(),
        );
        log::trace!("done writing command");
        let res = self
            .wait_for_command_complete(LE_OGF, LONG_TERM_KEY_REQUEST_REPLY_OCF)?
            .check_command_completed();
        log::trace!("got completion event");

        res
    }

    pub fn cmd_read_br_addr(&mut self) -> Result<[u8; 6], Error>
    where
        Self: Sized,
    {
        self.write_bytes(Command::ReadBrAddr.encode().as_slice());
        let res = self
            .wait_for_command_complete(INFORMATIONAL_OGF, READ_BD_ADDR_OCF)?
            .check_command_completed()?;
        match res {
            EventType::CommandComplete {
                num_packets: _,
                opcode: _,
                data,
            } => Ok(data.as_slice()[1..][..6].try_into().unwrap()),
            _ => Err(Error::Failed(0)),
        }
    }

    fn wait_for_command_complete(&mut self, ogf: u8, ocf: u16) -> Result<EventType, Error>
    where
        Self: Sized,
    {
        let timeout_at = self.connector.millis() + TIMEOUT_MILLIS;
        loop {
            let res = self.poll();
            if res.is_some() {
                log::debug!("polled while waiting {:?}", res);
            }

            match res {
                Some(PollResult::Event(event)) => match event {
                    EventType::CommandComplete { opcode: code, .. } if code == opcode(ogf, ocf) => {
                        return Ok(event);
                    }
                    _ => (),
                },
                _ => (),
            }

            if self.connector.millis() > timeout_at {
                return Err(Error::Timeout);
            }
        }
    }

    pub fn poll(&mut self) -> Option<PollResult>
    where
        Self: Sized,
    {
        // poll & process input
        let packet_type = self.connector.read();

        match packet_type {
            Some(packet_type) => match packet_type {
                PACKET_TYPE_COMMAND => {}
                PACKET_TYPE_ASYNC_DATA => {
                    let mut acl_packet = AclPacket::read(self.connector);
                    let wanted =
                        u16::from_le_bytes(acl_packet.data.as_slice()[..2].try_into().unwrap())
                            as usize;

                    // somewhat dirty way to handle re-assembling fragmented packets
                    loop {
                        log::debug!("Wanted = {}, actual = {}", wanted, acl_packet.data.len());

                        if wanted == acl_packet.data.len() - 4 {
                            break;
                        }

                        log::debug!("Need more!");
                        if self.connector.read() != Some(PACKET_TYPE_ASYNC_DATA) {
                            log::error!("Expected async data");
                        }

                        let next_acl_packet = AclPacket::read(self.connector);
                        acl_packet.data.append(next_acl_packet.data.as_slice());
                    }

                    return Some(PollResult::AsyncData(acl_packet));
                }
                PACKET_TYPE_EVENT => {
                    let event = EventType::read(self.connector);
                    return Some(PollResult::Event(event));
                }
                _ => {
                    // this is a serious error
                    panic!("Unknown packet type {}", packet_type);
                }
            },
            None => {}
        }

        None
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.connector.write(*b);
        }
    }
}

impl Data {
    fn read(connector: &dyn HciConnection, len: usize) -> Self {
        let mut data = [0u8; 256];
        for i in 0..len {
            loop {
                match connector.read() {
                    Some(byte) => {
                        data[i] = byte;
                        break;
                    }
                    None => {
                        // TODO timeout?
                    }
                };
            }
        }
        let mut data = Self::new(&data);
        data.len = len;
        data
    }
}

pub trait HciConnection {
    fn read(&self) -> Option<u8>;

    fn write(&self, data: u8);

    fn millis(&self) -> u64;
}

pub struct HciConnector<T>
where
    T: Read + Write,
{
    hci: RefCell<T>,
    get_millis: fn() -> u64,
}

impl<T> HciConnector<T>
where
    T: Read + Write,
{
    pub fn new(hci: T, get_millis: fn() -> u64) -> HciConnector<T> {
        HciConnector {
            hci: RefCell::new(hci),
            get_millis,
        }
    }
}

impl<T> HciConnection for HciConnector<T>
where
    T: Read + Write,
{
    fn read(&self) -> Option<u8> {
        let mut buf = [0u8];
        let res = self.hci.borrow_mut().read(&mut buf);
        match res {
            Ok(len) if len == 1 => Some(buf[0]),
            _ => None,
        }
    }

    fn write(&self, data: u8) {
        self.hci.borrow_mut().write(&[data]).ok();
    }

    fn millis(&self) -> u64 {
        (self.get_millis)()
    }
}

#[cfg(feature = "async")]
pub mod asynch {
    use super::*;

    pub struct Ble<T>
    where
        T: embedded_io_async::Read + embedded_io_async::Write,
    {
        hci: RefCell<T>,
        get_millis: fn() -> u64,
        rx: [u8; 256],
        rx_len: usize,
        rx_expected: usize,
        acl_pending: Option<AclPacket>,
        acl_wanted: usize,
    }

    impl<T> Ble<T>
    where
        T: embedded_io_async::Read + embedded_io_async::Write,
    {
        pub fn new(hci: T, get_millis: fn() -> u64) -> Ble<T> {
            Ble {
                hci: RefCell::new(hci),
                get_millis,
                rx: [0; 256],
                rx_len: 0,
                rx_expected: 1,
                acl_pending: None,
                acl_wanted: 0,
            }
        }

        fn millis(&self) -> u64 {
            (self.get_millis)()
        }

        pub async fn init(&mut self) -> Result<EventType, Error>
        where
            Self: Sized,
        {
            let res = self.cmd_reset().await?;
            self.cmd_set_event_mask([0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff])
                .await?;
            Ok(res)
        }

        pub async fn cmd_reset(&mut self) -> Result<EventType, Error>
        where
            Self: Sized,
        {
            self.write_bytes(Command::Reset.encode().as_slice()).await;
            self.wait_for_command_complete(CONTROLLER_OGF, RESET_OCF)
                .await?
                .check_command_completed()
        }

        pub async fn cmd_set_event_mask(&mut self, events: [u8; 8]) -> Result<EventType, Error>
        where
            Self: Sized,
        {
            self.write_bytes(Command::SetEventMask { events }.encode().as_slice())
                .await;
            self.wait_for_command_complete(CONTROLLER_OGF, SET_EVENT_MASK_OCF)
                .await?
                .check_command_completed()
        }

        pub async fn cmd_set_le_advertising_parameters(&mut self) -> Result<EventType, Error>
        where
            Self: Sized,
        {
            self.write_bytes(Command::LeSetAdvertisingParameters.encode().as_slice())
                .await;
            self.wait_for_command_complete(LE_OGF, SET_ADVERTISING_PARAMETERS_OCF)
                .await?
                .check_command_completed()
        }

        pub async fn cmd_set_le_advertising_parameters_custom(
            &mut self,
            params: &AdvertisingParameters,
        ) -> Result<EventType, Error>
        where
            Self: Sized,
        {
            self.write_bytes(
                Command::LeSetAdvertisingParametersCustom(params)
                    .encode()
                    .as_slice(),
            )
            .await;
            self.wait_for_command_complete(LE_OGF, SET_ADVERTISING_PARAMETERS_OCF)
                .await?
                .check_command_completed()
        }

        pub async fn cmd_set_le_advertising_data(&mut self, data: Data) -> Result<EventType, Error>
        where
            Self: Sized,
        {
            self.write_bytes(Command::LeSetAdvertisingData { data }.encode().as_slice())
                .await;
            self.wait_for_command_complete(LE_OGF, SET_ADVERTISING_DATA_OCF)
                .await?
                .check_command_completed()
        }

        pub async fn cmd_set_le_scan_rsp_data(&mut self, data: Data) -> Result<EventType, Error>
        where
            Self: Sized,
        {
            self.write_bytes(Command::LeSetScanRspData { data }.encode().as_slice())
                .await;
            self.wait_for_command_complete(LE_OGF, SET_SCAN_RSP_DATA_OCF)
                .await?
                .check_command_completed()
        }

        pub async fn cmd_set_le_advertise_enable(
            &mut self,
            enable: bool,
        ) -> Result<EventType, Error>
        where
            Self: Sized,
        {
            self.write_bytes(Command::LeSetAdvertiseEnable(enable).encode().as_slice())
                .await;
            self.wait_for_command_complete(LE_OGF, SET_ADVERTISE_ENABLE_OCF)
                .await?
                .check_command_completed()
        }

        pub async fn cmd_long_term_key_request_reply(
            &mut self,
            handle: u16,
            ltk: u128,
        ) -> Result<EventType, Error>
        where
            Self: Sized,
        {
            log::trace!("before, key = {:x}, handle = {:x}", ltk, handle);
            self.write_bytes(
                Command::LeLongTermKeyRequestReply { handle, ltk }
                    .encode()
                    .as_slice(),
            )
            .await;
            log::trace!("done writing command");
            let res = self
                .wait_for_command_complete(LE_OGF, LONG_TERM_KEY_REQUEST_REPLY_OCF)
                .await?
                .check_command_completed();
            log::trace!("got completion event");

            res
        }

        pub async fn cmd_read_br_addr(&mut self) -> Result<[u8; 6], Error>
        where
            Self: Sized,
        {
            self.write_bytes(Command::ReadBrAddr.encode().as_slice())
                .await;
            let res = self
                .wait_for_command_complete(INFORMATIONAL_OGF, READ_BD_ADDR_OCF)
                .await?
                .check_command_completed()?;
            match res {
                EventType::CommandComplete {
                    num_packets: _,
                    opcode: _,
                    data,
                } => Ok(data.as_slice()[1..][..6].try_into().unwrap()),
                _ => Err(Error::Failed(0)),
            }
        }

        pub(crate) async fn wait_for_command_complete(
            &mut self,
            ogf: u8,
            ocf: u16,
        ) -> Result<EventType, Error>
        where
            Self: Sized,
        {
            let timeout_at = self.millis() + TIMEOUT_MILLIS;
            loop {
                let res = self.poll().await;

                match res {
                    Some(PollResult::Event(event)) => match event {
                        EventType::CommandComplete { opcode: code, .. }
                            if code == opcode(ogf, ocf) =>
                        {
                            return Ok(event);
                        }
                        _ => (),
                    },
                    _ => (),
                }

                if self.millis() > timeout_at {
                    return Err(Error::Timeout);
                }
            }
        }

        pub async fn poll(&mut self) -> Option<PollResult>
        where
            Self: Sized,
        {
            let (packet_type, packet) = if self.acl_pending.is_some() {
                (PACKET_TYPE_ASYNC_DATA, Data::default())
            } else {
                self.read_hci_packet().await?
            };
            let mut cursor = AsyncCursor::new(packet.as_slice());

            match Some(packet_type) {
                Some(packet_type) => match packet_type {
                    PACKET_TYPE_COMMAND => {}
                    PACKET_TYPE_ASYNC_DATA => {
                        if self.acl_pending.is_none() {
                            let acl_packet = AclPacket::async_read(&mut cursor).await;
                            if acl_packet.data.len() < 4 {
                                return None;
                            }
                            self.acl_wanted = u16::from_le_bytes(
                                acl_packet.data.as_slice()[..2].try_into().ok()?,
                            ) as usize;
                            self.acl_pending = Some(acl_packet);
                        }

                        // somewhat dirty way to handle re-assembling fragmented packets
                        loop {
                            let actual = self.acl_pending.as_ref()?.data.len();
                            log::debug!("Wanted = {}, actual = {}", self.acl_wanted, actual);

                            let assembled_payload = actual.saturating_sub(4);
                            if assembled_payload == self.acl_wanted {
                                return self.acl_pending.take().map(PollResult::AsyncData);
                            }
                            if assembled_payload > self.acl_wanted {
                                self.acl_pending = None;
                                self.acl_wanted = 0;
                                return None;
                            }

                            log::debug!("Need more!");
                            let Some((next_type, next_packet)) = self.read_hci_packet().await
                            else {
                                return None;
                            };
                            if next_type == PACKET_TYPE_EVENT {
                                let mut event_cursor = AsyncCursor::new(next_packet.as_slice());
                                return Some(PollResult::Event(
                                    EventType::async_read(&mut event_cursor).await,
                                ));
                            }
                            if next_type != PACKET_TYPE_ASYNC_DATA {
                                continue;
                            }
                            let mut next_cursor = AsyncCursor::new(next_packet.as_slice());
                            let next_acl_packet = AclPacket::async_read(&mut next_cursor).await;
                            let pending = self.acl_pending.as_mut()?;
                            let remaining_payload = self.acl_wanted - assembled_payload;
                            let valid_continuation = next_acl_packet.handle == pending.handle
                                && matches!(
                                    next_acl_packet.boundary_flag,
                                    acl::BoundaryFlag::Continuing
                                )
                                && next_acl_packet.data.len() <= remaining_payload
                                && next_acl_packet.data.len() <= 256usize.saturating_sub(actual);
                            if !valid_continuation {
                                self.acl_pending = None;
                                self.acl_wanted = 0;
                                return None;
                            }
                            pending.data.append(next_acl_packet.data.as_slice());
                        }
                    }
                    PACKET_TYPE_EVENT => {
                        let event = EventType::async_read(&mut cursor).await;
                        return Some(PollResult::Event(event));
                    }
                    _ => {
                        // this is an serious error
                        panic!("Unknown packet type {}", packet_type);
                    }
                },
                None => {}
            }

            None
        }

        /// Read one complete HCI packet into persistent storage. Dropping this future at
        /// any await point preserves already-consumed bytes for the next call.
        async fn read_hci_packet(&mut self) -> Option<(u8, Data)> {
            loop {
                if self.rx_len < self.rx_expected {
                    let count = self
                        .hci
                        .borrow_mut()
                        .read(&mut self.rx[self.rx_len..self.rx_expected])
                        .await
                        .ok()?;
                    if count == 0 {
                        continue;
                    }
                    self.rx_len += count;
                }
                if self.rx_len == 1 {
                    self.rx_expected = match self.rx[0] {
                        PACKET_TYPE_EVENT => 3,
                        PACKET_TYPE_ASYNC_DATA => 5,
                        PACKET_TYPE_COMMAND => 1,
                        _ => {
                            self.rx_len = 0;
                            self.rx_expected = 1;
                            return None;
                        }
                    };
                }
                if self.rx_len == self.rx_expected {
                    self.rx_expected = match self.rx[0] {
                        PACKET_TYPE_EVENT if self.rx_len == 3 => 3 + self.rx[2] as usize,
                        PACKET_TYPE_ASYNC_DATA if self.rx_len == 5 => {
                            5 + u16::from_le_bytes([self.rx[3], self.rx[4]]) as usize
                        }
                        _ => self.rx_expected,
                    };
                    if self.rx_expected > self.rx.len() {
                        self.rx_len = 0;
                        self.rx_expected = 1;
                        return None;
                    }
                    if self.rx_len == self.rx_expected {
                        let packet_type = self.rx[0];
                        let packet = Data::new(&self.rx[1..self.rx_len]);
                        self.rx_len = 0;
                        self.rx_expected = 1;
                        return Some((packet_type, packet));
                    }
                }
            }
        }

        pub(crate) async fn write_bytes(&mut self, bytes: &[u8]) {
            self.hci.borrow_mut().write(bytes).await.unwrap();
        }
    }

    struct AsyncCursor<'a> {
        bytes: &'a [u8],
        offset: usize,
    }
    impl<'a> AsyncCursor<'a> {
        fn new(bytes: &'a [u8]) -> Self {
            Self { bytes, offset: 0 }
        }
    }
    impl embedded_io_async::ErrorType for AsyncCursor<'_> {
        type Error = core::convert::Infallible;
    }
    impl embedded_io_async::Read for AsyncCursor<'_> {
        async fn read(&mut self, out: &mut [u8]) -> Result<usize, Self::Error> {
            let count = out.len().min(self.bytes.len().saturating_sub(self.offset));
            out[..count].copy_from_slice(&self.bytes[self.offset..self.offset + count]);
            self.offset += count;
            Ok(count)
        }
    }

    impl Data {
        pub(crate) async fn async_read<T>(mut connector: T, len: usize) -> Self
        where
            T: embedded_io_async::Read,
        {
            let mut idx = 0;
            let mut data = [0u8; 256];
            loop {
                let l = connector.read(&mut data[idx..][..len]).await.unwrap();
                idx += l;

                if idx >= len {
                    break;
                }

                // TODO timeout?
            }

            let mut data = Self::new(&data);
            data.len = len;
            data
        }
    }
}

#[cfg(not(feature = "crypto"))]
pub mod no_rng {
    pub struct NoRng;

    impl rand_core::CryptoRng for NoRng {}

    impl rand_core::RngCore for NoRng {
        fn next_u32(&mut self) -> u32 {
            unimplemented!()
        }

        fn next_u64(&mut self) -> u64 {
            unimplemented!()
        }

        fn fill_bytes(&mut self, _dest: &mut [u8]) {
            unimplemented!()
        }

        fn try_fill_bytes(&mut self, _dest: &mut [u8]) -> Result<(), rand_core::Error> {
            unimplemented!()
        }
    }
}
