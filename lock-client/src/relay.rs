//! A lock in the emulator, through `emulator/bridge.py`.

use std::time::Duration;

use anyhow::{Context, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::link::{Air, Link};

/// Longer than the bridge itself waits.
const CONNECT_LIMIT: Duration = Duration::from_secs(60);

/// The bridge's address, such as `127.0.0.1:9600`.
pub struct Relay(pub String);

impl Air for Relay {
    async fn connect(&self) -> Result<Link> {
        let stream = TcpStream::connect(&self.0)
            .await
            .context("the bridge isn't running")?;
        stream.set_nodelay(true)?;
        let (mut from_bridge, mut to_bridge) = stream.into_split();
        let piece_len = timeout(CONNECT_LIMIT, from_bridge.read_u16_le())
            .await
            .context("the bridge did not reach the lock")?
            .context("the bridge could not connect to the lock")?;

        let (send, mut outgoing) = mpsc::channel::<Vec<u8>>(1);
        let (incoming, receive) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let write = async {
                while let Some(piece) = outgoing.recv().await {
                    let len = u16::try_from(piece.len()).unwrap_or(u16::MAX);
                    let framed = [&len.to_le_bytes()[..], &piece].concat();
                    if to_bridge.write_all(&framed).await.is_err() {
                        return;
                    }
                }
            };
            let read = async {
                while let Ok(len) = from_bridge.read_u16_le().await {
                    let mut piece = vec![0; usize::from(len)];
                    if from_bridge.read_exact(&mut piece).await.is_err()
                        || incoming.send(piece).is_err()
                    {
                        return;
                    }
                }
            };
            tokio::select! {
                () = write => {}
                () = read => {}
            }
            // The bridge disconnects when it sees this side close, and then
            // closes its own.
            let _ = to_bridge.shutdown().await;
            let mut rest = Vec::new();
            let _ = timeout(CONNECT_LIMIT, from_bridge.read_to_end(&mut rest)).await;
            drop(incoming);
        });
        Ok(Link::new(send, receive, usize::from(piece_len)))
    }
}
