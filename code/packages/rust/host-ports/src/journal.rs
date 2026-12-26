//! Port 4: an append-only durable byte log (with a typed
//! error).
//!
//! The port moves bytes. Records, checksums and versions belong to whoever
//! writes the log.

use alloc::vec::Vec;

/// Why the log could not be read or changed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JournalError {
    Full,
    Denied,
    Corrupt,
    Os(i64),
}

/// The journal port.
///
/// An `Err` from a change says only that it was not confirmed: part of an
/// append may be on disk (a torn tail), which is why the reader checks every
/// record and [`truncate`](JournalStore::truncate) exists.
pub trait JournalStore {
    /// The whole log, as it survived.
    fn load(&mut self) -> Result<Vec<u8>, JournalError>;
    /// Must not return `Ok` until the bytes are on stable storage.
    fn append(&mut self, bytes: &[u8]) -> Result<(), JournalError>;
    /// Puts `bytes` in the log's place: after a crash the log is the old one
    /// or the new one, never half of each.
    fn replace(&mut self, bytes: &[u8]) -> Result<(), JournalError>;
    /// Cuts the log to its first `len` bytes. A `len` at or past the end
    /// changes nothing (it never pads). Implementations may keep a copy of
    /// what they cut.
    fn truncate(&mut self, len: usize) -> Result<(), JournalError>;
}
