//! The real lock, over this computer's Bluetooth.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use btleplug::api::{
    Central, CentralEvent, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType,
};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::StreamExt;
use smart_lock_core::ble::{
    FLAG_PAIRING, FLAGS_COMPANY, FROM_LOCK_UUID, SERVICE_UUID, TO_LOCK_UUID,
};
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout, timeout_at};
use uuid::Uuid;

use crate::link::{Air, Link};

const SCAN_LIMIT: Duration = Duration::from_secs(20);
const CONNECT_LIMIT: Duration = Duration::from_secs(15);
const STEP_LIMIT: Duration = Duration::from_secs(8);
/// ATT header of a write.
const WRITE_OVERHEAD: u16 = 3;
/// Longest value that Bluetooth allows.
const MAX_VALUE: usize = 512;

/// A lock that was found by scanning.
pub struct Bluetooth {
    adapter: Adapter,
    lock: Peripheral,
}

impl Bluetooth {
    /// Look for a lock, with a certain name if one is given.
    pub async fn find(name: Option<&str>) -> Result<Self> {
        let adapter = Manager::new()
            .await?
            .adapters()
            .await?
            .into_iter()
            .next()
            .context("this computer has no Bluetooth")?;
        let service = Uuid::from_u128(SERVICE_UUID);
        let mut events = adapter.events().await?;
        adapter
            .start_scan(ScanFilter {
                services: vec![service],
            })
            .await
            .context("could not scan. Is Bluetooth on, and may this terminal use it?")?;
        println!("Looking for the lock...");

        let deadline = Instant::now() + SCAN_LIMIT;
        let found = loop {
            let Ok(event) = timeout_at(deadline, events.next()).await else {
                break None;
            };
            let id = match event.context("Bluetooth was turned off")? {
                CentralEvent::DeviceDiscovered(id) | CentralEvent::DeviceUpdated(id) => id,
                _ => continue,
            };
            let lock = adapter.peripheral(&id).await?;
            let Some(properties) = lock.properties().await? else {
                continue;
            };
            let its_name = properties.local_name.unwrap_or_default();
            if !properties.services.contains(&service)
                || name.is_some_and(|name| !name.eq_ignore_ascii_case(&its_name))
            {
                continue;
            }
            let pairing = properties
                .manufacturer_data
                .get(&FLAGS_COMPANY)
                .and_then(|data| data.first())
                .is_some_and(|flags| flags & FLAG_PAIRING != 0);
            let its_name = if its_name.is_empty() {
                "a lock without a name"
            } else {
                &its_name
            };
            let pairing = if pairing { ", open for pairing" } else { "" };
            println!("Found {its_name}{pairing}.");
            break Some(lock);
        };
        adapter.stop_scan().await?;
        match found {
            Some(lock) => Ok(Self { adapter, lock }),
            None => bail!("no lock found within {} seconds", SCAN_LIMIT.as_secs()),
        }
    }

    async fn characteristics(&self) -> Result<(Characteristic, Characteristic)> {
        timeout(STEP_LIMIT, self.lock.discover_services())
            .await
            .context("the lock did not list its services")??;
        let all = self.lock.characteristics();
        let find = |uuid| {
            all.iter()
                .find(|c| c.uuid == Uuid::from_u128(uuid))
                .cloned()
                .context("the lock does not have the expected service")
        };
        Ok((find(TO_LOCK_UUID)?, find(FROM_LOCK_UUID)?))
    }
}

impl Air for Bluetooth {
    async fn connect(&self) -> Result<Link> {
        let lock = self.lock.clone();
        // Before connecting, so that no event is missed.
        let mut events = self.adapter.events().await?;
        let mut notes = lock.notifications().await?;
        timeout(CONNECT_LIMIT, lock.connect())
            .await
            .context("could not connect to the lock")??;
        let ready = async {
            let (to_lock, from_lock) = self.characteristics().await?;
            timeout(STEP_LIMIT, lock.subscribe(&from_lock))
                .await
                .context("the lock did not accept the subscription")??;
            anyhow::Ok(to_lock)
        };
        let to_lock = match ready.await {
            Ok(to_lock) => to_lock,
            Err(error) => {
                let _ = timeout(STEP_LIMIT, lock.disconnect()).await;
                return Err(error);
            }
        };

        let piece_len = usize::from(lock.mtu() - WRITE_OVERHEAD).min(MAX_VALUE);
        let (send, mut outgoing) = mpsc::channel::<Vec<u8>>(1);
        let (incoming, receive) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let id = lock.id();
            let gone = async {
                while let Some(event) = events.next().await {
                    if matches!(&event, CentralEvent::DeviceDisconnected(other) if *other == id) {
                        return;
                    }
                }
            };
            let write = async {
                while let Some(piece) = outgoing.recv().await {
                    let written = lock.write(&to_lock, &piece, WriteType::WithResponse);
                    if !matches!(timeout(STEP_LIMIT, written).await, Ok(Ok(()))) {
                        return;
                    }
                }
            };
            let read = async {
                while let Some(note) = notes.next().await {
                    if note.uuid == Uuid::from_u128(FROM_LOCK_UUID)
                        && incoming.send(note.value).is_err()
                    {
                        return;
                    }
                }
            };
            tokio::select! {
                () = gone => {}
                () = write => {}
                () = read => {}
            }
            let _ = timeout(STEP_LIMIT, lock.disconnect()).await;
            // Only now does the other side learn that the connection is over.
            drop(incoming);
        });
        Ok(Link::new(send, receive, piece_len))
    }
}
