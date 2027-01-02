//! The seam between a log and whatever is built on it.
//!
//! A queue or a table needs four things from its log: replay it, append to it,
//! read a record back and compact it. Naming those as traits means the user can
//! be given something that is not a [`Log`], in particular one that fails in
//! ways a real medium would take a thousand runs to produce.
//!
//! ```text
//!   durable-queue ──▶ RecordSource / RecordStore ◀── Log<M> ──▶ LogMedium
//!                                               ◀── FaultyRecordStore (fake)
//! ```
//!
//! ## The contract a user may rely on
//!
//! * `Ok` from [`RecordStore::append`] means the record is durable.
//! * Replayed and read bytes are the bytes that were appended.
//! * [`LogError::Full`] from `append` wrote nothing.
//! * Any other error from `append` or `compact` leaves the outcome
//!   **unknown**: stop writing, reopen and read what is true.

use alloc::vec::Vec;

use crate::log::{
    Entry, Log, LogError, LogLimits, Position, RecordReader, Recovery, SnapshotSource,
};
use crate::medium::{Geometry, LogMedium};

/// An open log.
pub trait RecordStore {
    /// The medium's error.
    type Error;

    /// Appends a record. Durable when this returns `Ok`.
    fn append(&mut self, record: &[u8]) -> Result<Position, LogError<Self::Error>>;

    /// Replaces `out` with the payload of the record at `at`.
    fn read(&mut self, at: Position, out: &mut Vec<u8>) -> Result<(), LogError<Self::Error>>;

    /// Replaces the log by the snapshot `source` produces.
    fn compact(
        &mut self,
        source: &mut dyn SnapshotSource<Self::Error>,
    ) -> Result<(), LogError<Self::Error>>;

    /// An upper bound on what `append` could still accept.
    fn free_bytes(&self) -> u64;
}

/// A log that is not open yet.
pub trait RecordSource {
    /// The medium's error.
    type Error;
    /// What opening it gives.
    type Store: RecordStore<Error = Self::Error>;

    /// The shape of the space underneath, for capacity arithmetic.
    fn geometry(&self) -> Geometry;

    /// The limits the log will be held to.
    fn limits(&self) -> LogLimits;

    /// Opens the log, passing every live record to `visit` in order.
    #[allow(clippy::type_complexity)] // a pair and an error: nothing to name
    fn replay(
        self,
        visit: &mut dyn FnMut(Position, Entry<'_>),
    ) -> Result<(Self::Store, Recovery), LogError<Self::Error>>;
}

impl<M: LogMedium> RecordStore for Log<M> {
    type Error = M::Error;

    fn append(&mut self, record: &[u8]) -> Result<Position, LogError<M::Error>> {
        Log::append(self, record)
    }

    fn read(&mut self, at: Position, out: &mut Vec<u8>) -> Result<(), LogError<M::Error>> {
        RecordReader::read(self, at, out)
    }

    fn compact(
        &mut self,
        source: &mut dyn SnapshotSource<M::Error>,
    ) -> Result<(), LogError<M::Error>> {
        Log::compact(self, source)
    }

    fn free_bytes(&self) -> u64 {
        Log::free_bytes(self)
    }
}

/// The ordinary source: a [`Log`] on a medium.
pub struct LogSource<M: LogMedium> {
    /// Where the bytes are.
    pub medium: M,
    /// How the log is to be used.
    pub limits: LogLimits,
}

impl<M: LogMedium> RecordSource for LogSource<M> {
    type Error = M::Error;
    type Store = Log<M>;

    fn geometry(&self) -> Geometry {
        self.medium.geometry()
    }

    fn limits(&self) -> LogLimits {
        self.limits
    }

    fn replay(
        self,
        visit: &mut dyn FnMut(Position, Entry<'_>),
    ) -> Result<(Log<M>, Recovery), LogError<M::Error>> {
        Log::open(self.medium, self.limits, visit)
    }
}
