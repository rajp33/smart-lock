//! A lock without hardware, for the tests: the shared session code, with
//! channels in place of Bluetooth.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use rand_core::OsRng;
use smart_lock_core::access::crypto::LockKeys;
use smart_lock_core::access::log::describe;
use smart_lock_core::access::message::{Assembler, Kind, pieces};
use smart_lock_core::access::phones::Access;
use smart_lock_core::access::request::Reply;
use smart_lock_core::access::session::{Action, Session};
use smart_lock_core::access::storage::{RecordStore, StorageKey, StoreError};
use smart_lock_core::controller::{LockController, Sensing};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::link::{Air, Link};

const PIECE_LEN: usize = 182;

#[derive(Default)]
struct Memory(BTreeMap<u8, Vec<u8>>);

impl RecordStore for Memory {
    fn read(&mut self, slot: u8) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.0.get(&slot).cloned())
    }
    fn write(&mut self, slot: u8, record: &[u8]) -> Result<(), StoreError> {
        self.0.insert(slot, record.to_vec());
        Ok(())
    }
    fn erase(&mut self, slot: u8) -> Result<(), StoreError> {
        self.0.remove(&slot);
        Ok(())
    }
}

struct Inside {
    access: Access<Memory>,
    controller: LockController,
    moves: usize,
}

/// A simulated lock.
#[derive(Clone)]
pub struct Simulator {
    inside: Arc<Mutex<Inside>>,
    start: Instant,
    /// A faulty lock, which stays connected when it should hang up.
    never_hangs_up: bool,
}

impl Simulator {
    pub fn new() -> Self {
        let keys = LockKeys::generate(&mut OsRng);
        let access =
            Access::load(Memory::default(), StorageKey::DEVELOPMENT, keys, &mut OsRng).unwrap();
        let mut controller = LockController::new(Sensing::Assumed);
        controller.set_servo_ready();
        Self {
            inside: Arc::new(Mutex::new(Inside {
                access,
                controller,
                moves: 0,
            })),
            start: Instant::now(),
            never_hangs_up: false,
        }
    }

    pub fn faulty(mut self) -> Self {
        self.never_hangs_up = true;
        self
    }

    /// Hold the button, and read the label.
    pub fn open_window(&self) -> String {
        let mut inside = self.inside.lock().unwrap();
        inside.access.open_window(self.now_ms());
        inside.access.setup_code().to_text()
    }

    /// Requests that would have moved the servo.
    pub fn moves(&self) -> usize {
        self.inside.lock().unwrap().moves
    }

    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn status(&self, session: &mut Session) -> Option<(Kind, Vec<u8>)> {
        let inside = &mut *self.inside.lock().unwrap();
        let (status, jammed) = (inside.controller.status(), inside.controller.is_jammed());
        let sealed = session.status(status, jammed, &mut inside.access, &mut OsRng)?;
        Some((Kind::Sealed, sealed))
    }

    fn answer(
        &self,
        session: &mut Session,
        kind: Kind,
        message: Vec<u8>,
    ) -> Option<(Kind, Vec<u8>)> {
        let now = self.now_ms();
        let mut action = session.message(
            kind,
            message,
            &mut self.inside.lock().unwrap().access,
            now,
            &mut OsRng,
        );
        loop {
            let inside = &mut *self.inside.lock().unwrap();
            let sealed = match action {
                Action::Send(kind, message) => return Some((kind, message)),
                Action::Calculate(job) => {
                    let done = job.run::<OsRng>();
                    action = session.finish(done, &mut inside.access, now, &mut OsRng);
                    continue;
                }
                Action::SendStatus => break,
                Action::Move(request) => {
                    let result = inside.controller.request(request, now, &inside.access);
                    inside.moves += usize::from(result.is_ok());
                    session.moved(result)
                }
                Action::SendLogs => {
                    let lines = inside
                        .controller
                        .history()
                        .map(|record| describe(record, &inside.access, now))
                        .collect();
                    session.seal(&Reply::Logs { lines })
                }
                Action::Close => None,
            };
            return Some((Kind::Sealed, sealed?));
        }
        self.status(session)
    }

    async fn serve(
        self,
        mut from_phone: mpsc::Receiver<Vec<u8>>,
        to_phone: mpsc::UnboundedSender<Vec<u8>>,
    ) {
        let mut session = Session::new(self.now_ms());
        let mut assembler = Assembler::new();
        let mut shown = None;
        loop {
            let piece = tokio::time::timeout(Duration::from_millis(100), from_phone.recv()).await;
            let now = self.now_ms();
            let status = {
                let inside = &mut *self.inside.lock().unwrap();
                inside.controller.tick(now);
                if session.must_close(&inside.access, now) && !self.never_hangs_up {
                    return;
                }
                inside.controller.status()
            };
            let answer = match piece {
                Ok(None) => return,
                Ok(Some(piece)) => match assembler.push(&piece, |kind| session.limit(kind)) {
                    Ok(None) => continue,
                    Ok(Some((kind, message))) => self.answer(&mut session, kind, message),
                    Err(_) => None,
                },
                Err(_) if session.phone().is_some() && shown.is_some_and(|old| old != status) => {
                    self.status(&mut session)
                }
                Err(_) => {
                    shown = Some(status);
                    continue;
                }
            };
            shown = Some(status);
            match answer {
                Some((kind, message)) => {
                    for piece in pieces(kind, &message, PIECE_LEN) {
                        let _ = to_phone.send(piece);
                    }
                }
                None if self.never_hangs_up => {}
                None => return,
            }
        }
    }
}

impl Air for Simulator {
    async fn connect(&self) -> Result<Link> {
        let (to_lock, from_phone) = mpsc::channel(1);
        let (to_phone, from_lock) = mpsc::unbounded_channel();
        tokio::spawn(self.clone().serve(from_phone, to_phone));
        Ok(Link::new(to_lock, from_lock, PIECE_LEN))
    }
}

mod tests {
    use super::*;
    use crate::attacks;
    use crate::phone::Phone;
    use serde_json::json;
    use smart_lock_core::access::crypto::PairingCode;

    async fn owner(lock: &Simulator) -> Phone {
        let code = PairingCode::from_text(&lock.open_window()).unwrap();
        let mut phone = Phone::new();
        let client = phone.pair(lock, &code, "Mac").await.unwrap();
        client.close().await;
        phone
    }

    #[tokio::test(start_paused = true)]
    async fn test_owner_can_pair_lock_and_unlock() {
        let lock = Simulator::new();
        let phone = owner(&lock).await;
        let mut client = phone.connect(&lock).await.unwrap();
        client.unlock().await.unwrap();
        client.wait_for("unlocked").await.unwrap();
        client.request(json!({"cmd": "Lock"})).await.unwrap();
        client.wait_for("locked").await.unwrap();
        assert_eq!(lock.moves(), 2);
        let logs = client.request(json!({"cmd": "GetLogs"})).await.unwrap();
        assert_eq!(logs["lines"].as_array().unwrap().len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn test_owner_can_invite_rename_and_remove() {
        let lock = Simulator::new();
        let phone = owner(&lock).await;
        let mut client = phone.connect(&lock).await.unwrap();
        let answer = client
            .request(json!({"cmd": "Invite", "role": "member"}))
            .await
            .unwrap();
        let invite = PairingCode::from_text(answer["code"].as_str().unwrap()).unwrap();
        let mut second = Phone::new();
        second.pair(&lock, &invite, "Second").await.unwrap();
        let rename = json!({"cmd": "Rename", "id": second.id(), "name": "Kitchen"});
        client.request(rename).await.unwrap();
        let list = client.request(json!({"cmd": "Phones"})).await.unwrap();
        assert_eq!(list["phones"][1]["name"], "Kitchen");
        let remove = json!({"cmd": "Remove", "id": second.id()});
        client.request(remove).await.unwrap();
        assert!(second.connect(&lock).await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn test_every_attack_is_refused_without_a_movement() {
        let lock = Simulator::new();
        let phone = owner(&lock).await;
        let report = attacks::run(&lock, &phone).await.unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert!(report.refused >= 30, "{}", report.refused);
        assert_eq!(lock.moves(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn test_attacks_notice_a_lock_that_does_not_hang_up() {
        let lock = Simulator::new();
        let phone = owner(&lock).await;
        let report = attacks::run(&lock.faulty(), &phone).await.unwrap();
        assert!(report.failed.len() >= 15, "{:?}", report.failed);
    }

    #[test]
    fn test_saved_phone_keeps_its_keys() {
        let folder = std::env::temp_dir().join(format!("lock-client-{}", std::process::id()));
        let path = folder.join("test.json");
        assert!(Phone::load(&path).unwrap().is_none());
        let phone = Phone::new();
        phone.save(&path).unwrap();
        let loaded = Phone::load(&path).unwrap().unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(loaded.keys(), phone.keys());
        assert_eq!(loaded.sign(b"text"), phone.sign(b"text"));
    }
}
