//! Messages, and how they are split into pieces that fit in a Bluetooth write.
//!
//! Every piece starts with one byte: the kind of message, and whether more
//! pieces of the same message follow.

use alloc::vec::Vec;

/// Set in the first byte while more pieces follow.
const MORE: u8 = 0x80;

/// The largest message a phone can send before it is accepted.
pub const MAX_BEFORE_ACCEPTANCE: usize = 5_399;

/// The kinds of message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(u8)]
pub enum Kind {
    /// Phone: send me your public keys.
    GetKeys = 1,
    /// Lock: its two public keys.
    Keys = 2,
    /// Phone: start a session as an enrolled phone.
    Hello = 3,
    /// Phone: start pairing with the setup code.
    HelloSetup = 4,
    /// Phone: start pairing with an invite.
    HelloInvite = 5,
    /// Lock: its half of the handshake.
    Reply = 6,
    /// Either: an encrypted message.
    Sealed = 7,
}

impl Kind {
    pub(super) fn from_byte(byte: u8) -> Option<Self> {
        [
            Kind::GetKeys,
            Kind::Keys,
            Kind::Hello,
            Kind::HelloSetup,
            Kind::HelloInvite,
            Kind::Reply,
            Kind::Sealed,
        ]
        .into_iter()
        .find(|kind| *kind as u8 == byte)
    }
}

/// Why a piece was refused. The connection must end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum PieceError {
    /// The piece is empty or of an unknown kind.
    Malformed,
    /// The kind is not allowed now.
    NotAllowed,
    /// A different message started before this one was complete.
    Mixed,
    /// The message is longer than its kind allows.
    TooLong,
}

/// Puts the pieces of one message at a time back together.
#[derive(Debug, Default)]
pub struct Assembler {
    current: Option<(Kind, Vec<u8>)>,
}

impl Assembler {
    /// Create an empty assembler.
    pub const fn new() -> Self {
        Self { current: None }
    }

    /// Add a piece. Returns the message when it is complete.
    ///
    /// `limit` gives the longest message of a kind that is allowed now, or
    /// `None` if that kind isn't. It is applied before anything is stored.
    pub fn push(
        &mut self,
        piece: &[u8],
        limit: impl Fn(Kind) -> Option<usize>,
    ) -> Result<Option<(Kind, Vec<u8>)>, PieceError> {
        let (&head, data) = piece.split_first().ok_or(PieceError::Malformed)?;
        let kind = Kind::from_byte(head & !MORE).ok_or(PieceError::Malformed)?;
        let limit = limit(kind).ok_or(PieceError::NotAllowed)?;

        let (started, message) = self.current.get_or_insert_with(|| (kind, Vec::new()));
        if *started != kind {
            return Err(PieceError::Mixed);
        }
        if message.len() + data.len() > limit {
            return Err(PieceError::TooLong);
        }
        // An empty piece with more to come would let a sender stall for free.
        if data.is_empty() && head & MORE != 0 {
            return Err(PieceError::Malformed);
        }
        message.extend_from_slice(data);
        if head & MORE == 0 {
            Ok(self.current.take())
        } else {
            Ok(None)
        }
    }
}

/// Split a message into pieces of at most `piece_len` bytes, first byte included.
///
/// `piece_len` must be at least 2.
pub fn pieces(
    kind: Kind,
    message: &[u8],
    piece_len: usize,
) -> impl Iterator<Item = Vec<u8>> + use<'_> {
    let data_len = piece_len.max(2) - 1;
    let count = message.len().div_ceil(data_len).max(1);
    (0..count).map(move |index| {
        let start = index * data_len;
        let data = &message[start..message.len().min(start + data_len)];
        let more = if index + 1 < count { MORE } else { 0 };
        let mut piece = Vec::with_capacity(data.len() + 1);
        piece.push(kind as u8 | more);
        piece.extend_from_slice(data);
        piece
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn any_kind(_: Kind) -> Option<usize> {
        Some(MAX_BEFORE_ACCEPTANCE)
    }

    #[test]
    fn test_oversized_message_is_refused_before_it_is_stored() {
        let mut assembler = Assembler::new();
        let limit = |_| Some(10);
        assert_eq!(assembler.push(&[0x83, 1, 2, 3, 4, 5, 6], limit), Ok(None));
        assert_eq!(
            assembler.push(&[0x83, 1, 2, 3, 4, 5], limit),
            Err(PieceError::TooLong)
        );
    }

    #[test]
    fn test_unknown_mixed_and_disallowed_kinds_are_refused() {
        let mut assembler = Assembler::new();
        assert_eq!(assembler.push(&[], any_kind), Err(PieceError::Malformed));
        assert_eq!(
            assembler.push(&[0, 1], any_kind),
            Err(PieceError::Malformed)
        );
        assert_eq!(
            assembler.push(&[8, 1], any_kind),
            Err(PieceError::Malformed)
        );
        assert_eq!(
            assembler.push(&[0x83], any_kind),
            Err(PieceError::Malformed)
        );
        assert_eq!(
            assembler.push(&[3, 1], |_| None),
            Err(PieceError::NotAllowed)
        );
        let mut assembler = Assembler::new();
        assert_eq!(assembler.push(&[0x83, 1], any_kind), Ok(None));
        assert_eq!(assembler.push(&[7, 1], any_kind), Err(PieceError::Mixed));
    }

    proptest! {
        #[test]
        fn test_split_message_comes_back_whole(
            message in proptest::collection::vec(any::<u8>(), 0..MAX_BEFORE_ACCEPTANCE),
            piece_len in 2usize..512,
        ) {
            let mut assembler = Assembler::new();
            let mut result = None;
            for piece in pieces(Kind::Sealed, &message, piece_len) {
                prop_assert!(result.is_none());
                prop_assert!(piece.len() <= piece_len);
                result = assembler.push(&piece, super::tests::any_kind).unwrap();
            }
            prop_assert_eq!(result, Some((Kind::Sealed, message)));
        }

        #[test]
        fn test_random_pieces_never_panic_or_pass_the_limit(
            input in proptest::collection::vec(
                proptest::collection::vec(any::<u8>(), 0..300), 0..40),
        ) {
            let mut assembler = Assembler::new();
            for piece in input {
                match assembler.push(&piece, |_| Some(500)) {
                    Ok(Some((_, message))) => prop_assert!(message.len() <= 500),
                    Ok(None) => {}
                    Err(_) => break,
                }
            }
        }
    }
}
