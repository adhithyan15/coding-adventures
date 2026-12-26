//! The small, bounded byte strings the table is made of.
//!
//! Each has a fixed maximum length, checked at construction, so that nothing
//! downstream needs to check again and a hostile caller cannot make a record
//! arbitrarily large.

use alloc::vec::Vec;

/// The name of a request: 1 to 64 bytes chosen by the caller.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Key(Vec<u8>);

impl Key {
    /// Longest value accepted.
    pub const MAX: usize = 64;

    /// `None` if the length is out of bounds.
    pub fn new(bytes: &[u8]) -> Option<Self> {
        (!bytes.is_empty() && bytes.len() <= Self::MAX).then(|| Key(bytes.to_vec()))
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// The caller's handle to work in progress (an item number, say): 0 to 64
/// bytes. It is what a repeat of an unfinished request is answered with.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Note(Vec<u8>);

impl Note {
    /// Longest value accepted.
    pub const MAX: usize = 64;

    /// `None` if the length is out of bounds.
    pub fn new(bytes: &[u8]) -> Option<Self> {
        (bytes.len() <= Self::MAX).then(|| Note(bytes.to_vec()))
    }

    /// The empty value.
    pub fn empty() -> Self {
        Note(Vec::new())
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// How the work ended: 0 to 256 bytes, replayed to later repeats.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Outcome(Vec<u8>);

impl Outcome {
    /// Longest value accepted.
    pub const MAX: usize = 256;

    /// `None` if the length is out of bounds.
    pub fn new(bytes: &[u8]) -> Option<Self> {
        (bytes.len() <= Self::MAX).then(|| Outcome(bytes.to_vec()))
    }

    /// The empty value.
    pub fn empty() -> Self {
        Outcome(Vec::new())
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// The caller's digest of the whole request. The crate compares it and never
/// computes it: two requests under one key with different digests are a
/// mistake somewhere, not a retry.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Fingerprint(pub [u8; 32]);

/// What a request under a key means right now.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Begin {
    /// Never seen (or expired): do the work.
    Fresh,
    /// Started and not finished. After a crash this is real information: the
    /// first attempt may have had its effect, and only the caller can find out.
    InProgress(Note),
    /// Finished: answer with this and do nothing.
    Replay(Outcome),
    /// The key is in use for a different request.
    Conflict,
    /// No entry, but records may have been lost, so this may be a repeat. Do
    /// not do the work: a person must look, then
    /// release each cause [`Store::held`](crate::Store::held) reports.
    Held,
}

/// Why records may be missing. The order is the order of severity.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum HoldCause {
    /// An interrupted or rotted last write: at most one record is gone,
    /// **assuming only the last write is damaged** (DQ00). One damaged region
    /// that covers the last entry and its commit record looks the same and
    /// loses both.
    Torn,
    /// The log was salvaged: any number of records may be gone.
    Salvaged,
}
