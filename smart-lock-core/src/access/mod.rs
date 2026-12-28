//! Enrolled phones over Bluetooth: who may connect, and what they may do.
//!
//! Nothing here touches hardware. The firmware brings messages, time, random
//! numbers and flash, and carries out the [`session::Action`]s it gets back.
//!
//! - [`message`] splits messages into pieces and limits their size
//! - [`crypto`] and [`handshake`] prove who is on the other side
//! - [`phones`] keeps the enrolled phones, roles, pairing and invites
//! - [`request`] is what an accepted phone can ask for
//! - [`session`] runs one connection on the lock
//! - [`passkey`] checks Touch ID or Face ID
//! - [`storage`] protects the saved records

pub mod crypto;
pub mod flash;
pub mod handshake;
pub mod log;
pub mod message;
pub mod passkey;
pub mod phones;
pub mod request;
pub mod session;
pub mod storage;

#[cfg(test)]
pub(crate) mod testing;
