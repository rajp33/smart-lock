#![cfg(feature = "async")]

use core::convert::Infallible;
use std::future::{poll_fn, Future};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use bleps::asynch::Ble;
use bleps::event::EventType;
use bleps::PollResult;
use embedded_io_async::{ErrorType, Read, Write};

/// A byte-at-a-time transport that returns `Pending` between every successful
/// read. The test driver drops the enclosing `Ble::poll` future at each such
/// boundary and creates a new one.
struct ChunkedTransport {
    input: Vec<u8>,
    offset: usize,
    yield_next: bool,
}

impl ChunkedTransport {
    fn new(input: &[u8]) -> Self {
        Self {
            input: input.to_vec(),
            offset: 0,
            yield_next: false,
        }
    }
}

impl ErrorType for ChunkedTransport {
    type Error = Infallible;
}

impl Read for ChunkedTransport {
    async fn read(&mut self, output: &mut [u8]) -> Result<usize, Self::Error> {
        poll_fn(|cx| {
            if self.yield_next {
                self.yield_next = false;
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            if output.is_empty() || self.offset == self.input.len() {
                return Poll::Ready(Ok(0));
            }
            output[0] = self.input[self.offset];
            self.offset += 1;
            self.yield_next = true;
            Poll::Ready(Ok(1))
        })
        .await
    }
}

impl Write for ChunkedTransport {
    async fn write(&mut self, input: &[u8]) -> Result<usize, Self::Error> {
        Ok(input.len())
    }
}

struct NoopWake;

impl Wake for NoopWake {
    fn wake(self: Arc<Self>) {}
}

fn poll_with_cancellation(ble: &mut Ble<ChunkedTransport>) -> PollResult {
    let waker = Waker::from(Arc::new(NoopWake));
    let mut cx = Context::from_waker(&waker);

    for _ in 0..2048 {
        // Creating and dropping this future on every iteration is the
        // regression condition: bytes already consumed must live in `Ble`.
        let mut receive = Box::pin(ble.poll());
        match Pin::new(&mut receive).poll(&mut cx) {
            Poll::Ready(Some(packet)) => return packet,
            Poll::Ready(None) | Poll::Pending => {}
        }
    }
    panic!("packet did not complete after repeated cancellation");
}

fn now() -> u64 {
    0
}

#[test]
fn event_survives_cancellation_at_each_read_boundary() {
    // Command Complete: one command packet, Reset opcode, success status.
    let bytes = [0x04, 0x0e, 0x04, 0x01, 0x03, 0x0c, 0x00];
    let mut ble = Ble::new(ChunkedTransport::new(&bytes), now);

    match poll_with_cancellation(&mut ble) {
        PollResult::Event(EventType::CommandComplete {
            num_packets,
            opcode,
            data,
        }) => {
            assert_eq!(num_packets, 1);
            assert_eq!(opcode, 0x0c03);
            assert_eq!(data.as_slice(), &[0]);
        }
        packet => panic!("unexpected packet: {packet:?}"),
    }
}

#[test]
fn acl_packet_survives_cancellation_at_each_read_boundary() {
    // Complete ACL packet, handle 1, containing an empty L2CAP payload on CID 4.
    let bytes = [0x02, 0x01, 0x30, 0x04, 0x00, 0x00, 0x00, 0x04, 0x00];
    let mut ble = Ble::new(ChunkedTransport::new(&bytes), now);

    match poll_with_cancellation(&mut ble) {
        PollResult::AsyncData(packet) => {
            assert_eq!(packet.handle, 1);
            assert_eq!(packet.data.as_slice(), &[0x00, 0x00, 0x04, 0x00]);
        }
        packet => panic!("unexpected packet: {packet:?}"),
    }
}

#[test]
fn malformed_and_oversize_headers_are_discarded_without_panicking() {
    let mut bytes = vec![
        0xff, // Unknown packet type.
        0x02, 0x01, 0x00, 0xff, 0xff, // ACL length exceeds the receive buffer.
    ];
    // A valid event after the malformed headers proves the receiver recovered.
    bytes.extend_from_slice(&[0x04, 0x0e, 0x04, 0x01, 0x03, 0x0c, 0x00]);
    let mut ble = Ble::new(ChunkedTransport::new(&bytes), now);

    assert!(matches!(
        poll_with_cancellation(&mut ble),
        PollResult::Event(EventType::CommandComplete { opcode: 0x0c03, .. })
    ));
}

#[test]
fn fragmented_acl_survives_cancellation_and_interleaved_event() {
    let mut bytes = vec![
        // First ACL fragment: L2CAP declares four payload bytes; this HCI
        // packet carries its four-byte header and only the first two bytes.
        0x02, 0x01, 0x20, 0x06, 0x00, 0x04, 0x00, 0x04, 0x00, 0xaa, 0xbb,
    ];
    // Controllers may emit unrelated events while an L2CAP packet is being
    // reassembled. It must be delivered exactly once without dropping the
    // accumulated ACL fragment.
    bytes.extend_from_slice(&[0x04, 0x0e, 0x04, 0x01, 0x03, 0x0c, 0x00]);
    // Continuing ACL fragment with the remaining payload bytes.
    bytes.extend_from_slice(&[0x02, 0x01, 0x10, 0x02, 0x00, 0xcc, 0xdd]);

    let mut ble = Ble::new(ChunkedTransport::new(&bytes), now);
    assert!(matches!(
        poll_with_cancellation(&mut ble),
        PollResult::Event(EventType::CommandComplete { opcode: 0x0c03, .. })
    ));

    match poll_with_cancellation(&mut ble) {
        PollResult::AsyncData(packet) => {
            assert_eq!(packet.handle, 1);
            assert_eq!(
                packet.data.as_slice(),
                &[0x04, 0x00, 0x04, 0x00, 0xaa, 0xbb, 0xcc, 0xdd]
            );
        }
        packet => panic!("unexpected packet: {packet:?}"),
    }
}

fn append_healthy_event_and_acl(bytes: &mut Vec<u8>) {
    bytes.extend_from_slice(&[0x04, 0x0e, 0x04, 0x01, 0x03, 0x0c, 0x00]);
    bytes.extend_from_slice(&[0x02, 0x01, 0x30, 0x04, 0x00, 0x00, 0x00, 0x04, 0x00]);
}

fn assert_recovers_with_healthy_event_and_acl(bytes: &[u8]) {
    let mut ble = Ble::new(ChunkedTransport::new(bytes), now);
    assert!(matches!(
        poll_with_cancellation(&mut ble),
        PollResult::Event(EventType::CommandComplete { opcode: 0x0c03, .. })
    ));
    match poll_with_cancellation(&mut ble) {
        PollResult::AsyncData(packet) => {
            assert_eq!(packet.handle, 1);
            assert_eq!(packet.data.as_slice(), &[0x00, 0x00, 0x04, 0x00]);
        }
        packet => panic!("unexpected packet after malformed fragments: {packet:?}"),
    }
}

#[test]
fn continuation_exceeding_declared_l2cap_length_is_discarded() {
    let mut bytes = vec![
        // L2CAP declares one payload byte, but the first fragment contains only
        // its header, requiring a continuation.
        0x02, 0x01, 0x20, 0x04, 0x00, 0x01, 0x00, 0x04, 0x00,
        // A mismatched-handle continuation supplies two bytes, exceeding the
        // declared payload length. The entire fragmented packet is malformed.
        0x02, 0x02, 0x10, 0x02, 0x00, 0xaa, 0xbb,
    ];
    append_healthy_event_and_acl(&mut bytes);

    assert_recovers_with_healthy_event_and_acl(&bytes);
}

#[test]
fn fragmented_acl_exceeding_reassembly_capacity_is_discarded() {
    let mut bytes = vec![
        // First fragment: L2CAP length 255 plus its header cannot fit in the
        // stack's 256-byte Data buffer once the continuation is appended.
        0x02, 0x01, 0x20, 0xfb, 0x00, 0xff, 0x00, 0x04, 0x00,
    ];
    bytes.extend(std::iter::repeat_n(0xaa, 247));
    bytes.extend_from_slice(&[0x02, 0x01, 0x10, 0x0a, 0x00]);
    bytes.extend(std::iter::repeat_n(0xbb, 10));
    append_healthy_event_and_acl(&mut bytes);

    assert_recovers_with_healthy_event_and_acl(&bytes);
}
