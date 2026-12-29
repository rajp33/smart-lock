//! A lock without hardware: the shared session code and controller, moved
//! along by the page's clock.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use rand_core::OsRng;
use smart_lock_core::access::crypto::LockKeys;
use smart_lock_core::access::log::describe;
use smart_lock_core::access::message::{Assembler, Kind, pieces};
use smart_lock_core::access::phones::Access;
use smart_lock_core::access::request::Reply;
use smart_lock_core::access::session::{Action, Session};
use smart_lock_core::access::storage::{RecordStore, StorageKey, StoreError};
use smart_lock_core::controller::{Accepted, LockController, LockReport, LockStatus, Sensing};
use smart_lock_core::permission;
use smart_lock_core::position::Position;
use wasm_bindgen::prelude::*;

/// What a Mac's Bluetooth leaves for a notification.
const PIECE_LEN: usize = 182;
/// How long a simulated turn takes.
const TURN_MS: u64 = 700;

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
    /// Where the bolt is going, and when it gets there.
    turning: Option<(Position, u64)>,
    stuck: bool,
}

impl Inside {
    fn tick(&mut self, now_ms: u64) {
        if let Some((target, at_ms)) = self.turning
            && now_ms >= at_ms
        {
            self.turning = None;
            self.controller.position_changed(target, now_ms);
        }
        self.controller.tick(now_ms);
    }

    fn ask(
        &mut self,
        request: permission::Request,
        now_ms: u64,
        session: &mut Session,
    ) -> Option<Vec<u8>> {
        let result = self.controller.request(request, now_ms, &self.access);
        if let Ok(Accepted::Move(action)) = result {
            self.controller.position_changed(Position::Between, now_ms);
            if !self.stuck {
                let target = match action {
                    permission::Action::Lock => Position::Locked,
                    permission::Action::Unlock => Position::Unlocked,
                };
                self.turning = Some((target, now_ms + TURN_MS));
            }
        }
        session.moved(result)
    }
}

/// A simulated lock. It starts locked, with nobody enrolled.
#[wasm_bindgen]
pub struct SimulatedLock(Rc<RefCell<Inside>>);

#[wasm_bindgen]
impl SimulatedLock {
    /// Make a lock.
    ///
    /// # Errors
    ///
    /// If it can't make its keys.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Result<SimulatedLock, JsError> {
        let keys = LockKeys::generate(&mut OsRng);
        let access = Access::load(Memory::default(), StorageKey::DEVELOPMENT, keys, &mut OsRng)
            .map_err(|_| JsError::new("no keys"))?;
        let mut controller = LockController::new(Sensing::Switches);
        controller.set_servo_ready();
        controller.position_changed(Position::Locked, 0);
        Ok(Self(Rc::new(RefCell::new(Inside {
            access,
            controller,
            turning: None,
            stuck: false,
        }))))
    }

    /// Hold the button for 3 seconds. Links must be dropped as well.
    pub fn hold_button(&self, now_ms: f64) {
        self.0.borrow_mut().access.open_window(now_ms as u64);
    }

    /// Read the label.
    pub fn setup_code(&self) -> String {
        self.0.borrow().access.setup_code().to_text()
    }

    /// Turn the thumb turn or the key.
    pub fn turn_by_hand(&self, locked: bool, now_ms: f64) {
        let target = if locked {
            Position::Locked
        } else {
            Position::Unlocked
        };
        let inside = &mut *self.0.borrow_mut();
        inside.turning = None;
        inside.controller.position_changed(target, now_ms as u64);
    }

    /// Let the bolt stop partway from now on, or not.
    pub fn set_stuck(&self, stuck: bool) {
        self.0.borrow_mut().stuck = stuck;
    }

    /// Whether the bolt is out.
    pub fn is_locked(&self) -> bool {
        self.0.borrow().controller.status() == LockStatus::Locked
    }

    /// Connect a phone.
    pub fn connect(&self, now_ms: f64) -> SimulatedLink {
        SimulatedLink {
            inside: self.0.clone(),
            session: Session::new(now_ms as u64),
            assembler: Assembler::new(),
            shown: None,
            outgoing: VecDeque::new(),
            open: true,
        }
    }
}

/// One phone's connection to a [`SimulatedLock`].
#[wasm_bindgen]
pub struct SimulatedLink {
    inside: Rc<RefCell<Inside>>,
    session: Session,
    assembler: Assembler,
    shown: Option<LockReport>,
    outgoing: VecDeque<Vec<u8>>,
    open: bool,
}

impl SimulatedLink {
    fn queue(&mut self, kind: Kind, message: &[u8]) {
        self.outgoing.extend(pieces(kind, message, PIECE_LEN));
    }

    fn send_status(&mut self) {
        let sealed = {
            let inside = &mut *self.inside.borrow_mut();
            let report = inside.controller.report();
            self.shown = Some(report);
            self.session.status(report, &mut inside.access, &mut OsRng)
        };
        match sealed {
            Some(sealed) => self.queue(Kind::Sealed, &sealed),
            None => self.open = false,
        }
    }

    fn answer(&mut self, kind: Kind, message: Vec<u8>, now_ms: u64) {
        let mut action = {
            let inside = &mut *self.inside.borrow_mut();
            self.session
                .message(kind, message, &mut inside.access, now_ms, &mut OsRng)
        };
        loop {
            let sealed = match action {
                Action::Send(kind, message) => return self.queue(kind, &message),
                Action::Calculate(job) => {
                    let done = job.run::<OsRng>();
                    let inside = &mut *self.inside.borrow_mut();
                    action = self
                        .session
                        .finish(done, &mut inside.access, now_ms, &mut OsRng);
                    continue;
                }
                Action::SendStatus => return self.send_status(),
                Action::Move(request) => {
                    self.inside
                        .borrow_mut()
                        .ask(request, now_ms, &mut self.session)
                }
                Action::SendLogs => {
                    let inside = self.inside.borrow();
                    let lines = inside
                        .controller
                        .history()
                        .map(|record| describe(record, &inside.access, now_ms))
                        .collect();
                    self.session.seal(&Reply::Logs { lines })
                }
                Action::Close => None,
            };
            return match sealed {
                Some(sealed) => self.queue(Kind::Sealed, &sealed),
                None => self.open = false,
            };
        }
    }
}

#[wasm_bindgen]
impl SimulatedLink {
    /// The phone writes a piece.
    pub fn write(&mut self, piece: &[u8], now_ms: f64) {
        let session = &self.session;
        match self.assembler.push(piece, |kind| session.limit(kind)) {
            Ok(None) => {}
            Ok(Some((kind, message))) => self.answer(kind, message, now_ms as u64),
            Err(_) => self.open = false,
        }
    }

    /// Let time pass. Call this about ten times a second.
    pub fn tick(&mut self, now_ms: f64) {
        let now_ms = now_ms as u64;
        let report = {
            let inside = &mut *self.inside.borrow_mut();
            inside.tick(now_ms);
            if self.session.must_close(&inside.access, now_ms) {
                self.open = false;
            }
            inside.controller.report()
        };
        if self.open && self.shown.is_some_and(|shown| shown != report) {
            self.send_status();
        }
    }

    /// The next piece for the phone.
    pub fn read(&mut self) -> Option<Vec<u8>> {
        self.outgoing.pop_front()
    }

    /// Whether the lock is still connected.
    pub fn is_open(&self) -> bool {
        self.open
    }
}
