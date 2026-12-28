//! A connection that carries message pieces, over Bluetooth or to a simulated
//! lock in the tests.

use std::future::Future;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use smart_lock_core::access::message::{Assembler, Kind, pieces};
use tokio::sync::mpsc;
use tokio::time::timeout;

/// Longest message to accept from the lock.
const MAX_FROM_LOCK: usize = 16_384;
/// Time to wait for an answer.
const ANSWER_LIMIT: Duration = Duration::from_secs(8);

/// Makes connections to one lock.
pub trait Air {
    /// Connect to the lock.
    fn connect(&self) -> impl Future<Output = Result<Link>>;
}

/// One connection. Whoever carries the pieces ends it by dropping its halves.
pub struct Link {
    to_lock: mpsc::Sender<Vec<u8>>,
    from_lock: mpsc::UnboundedReceiver<Vec<u8>>,
    piece_len: usize,
    assembler: Assembler,
}

/// How a wait for the lock ended.
pub enum Heard {
    /// A message.
    Message(Kind, Vec<u8>),
    /// The lock disconnected.
    HungUp,
    /// Nothing happened.
    Silence,
}

impl Link {
    /// Wrap the two halves. `piece_len` is the longest piece that fits.
    pub fn new(
        to_lock: mpsc::Sender<Vec<u8>>,
        from_lock: mpsc::UnboundedReceiver<Vec<u8>>,
        piece_len: usize,
    ) -> Self {
        Self {
            to_lock,
            from_lock,
            piece_len,
            assembler: Assembler::new(),
        }
    }

    /// The longest piece that fits.
    pub const fn piece_len(&self) -> usize {
        self.piece_len
    }

    /// Send one piece as it is. Fails if the lock has hung up.
    pub async fn send_piece(&self, piece: Vec<u8>) -> Result<()> {
        self.to_lock
            .send(piece)
            .await
            .ok()
            .context("the lock disconnected")
    }

    /// Send a message.
    pub async fn send(&self, kind: Kind, message: &[u8]) -> Result<()> {
        for piece in pieces(kind, message, self.piece_len) {
            self.send_piece(piece).await?;
        }
        Ok(())
    }

    /// Wait for a message or the end.
    pub async fn hear(&mut self, limit: Duration) -> Result<Heard> {
        let next = async {
            while let Some(piece) = self.from_lock.recv().await {
                match self.assembler.push(&piece, |_| Some(MAX_FROM_LOCK)) {
                    Ok(Some((kind, message))) => return Ok(Heard::Message(kind, message)),
                    Ok(None) => {}
                    Err(error) => bail!("the lock sent a broken message: {error:?}"),
                }
            }
            Ok(Heard::HungUp)
        };
        timeout(limit, next).await.unwrap_or(Ok(Heard::Silence))
    }

    /// Wait for a message of a certain kind.
    pub async fn expect(&mut self, expected: Kind) -> Result<Vec<u8>> {
        match self.hear(ANSWER_LIMIT).await? {
            Heard::Message(kind, message) if kind == expected => Ok(message),
            Heard::Message(kind, _) => bail!("the lock sent {kind:?} instead of {expected:?}"),
            Heard::HungUp => bail!("the lock disconnected"),
            Heard::Silence => bail!("the lock did not answer"),
        }
    }

    /// Disconnect, and wait until that is done.
    pub async fn close(self) {
        let Self {
            to_lock,
            mut from_lock,
            ..
        } = self;
        drop(to_lock);
        while from_lock.recv().await.is_some() {}
    }
}
