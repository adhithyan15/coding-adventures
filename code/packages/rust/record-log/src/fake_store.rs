//! A store that fails on demand, at the level of records.
//!
//! [`FaultyMedium`](crate::FaultyMedium) breaks bytes; this breaks the
//! answers. It wraps any [`RecordSource`] or [`RecordStore`] and follows a
//! [`FaultPlan`], which the test keeps so that it can see what happened.
//!
//! It does **not** poison itself after a failure the way [`Log`](crate::Log)
//! does: the user of a store is expected to stop on its own, and a test can
//! see whether it did.

use alloc::vec::Vec;

use fault_plan::FaultPlan;

use crate::log::{Entry, LogError, LogLimits, Position, RecordReader, Recovery, SnapshotSource};
use crate::medium::Geometry;
use crate::store::{RecordSource, RecordStore};

/// The operations a fault can be attached to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StoreOp {
    /// `replay`
    Replay,
    /// `append`
    Append,
    /// `read`
    Read,
    /// `compact`
    Compact,
}

/// What can go wrong.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StoreEffect<E> {
    /// The call is refused; nothing happens.
    Fail(LogError<E>),
    /// The call happens and then reports this error, so the caller cannot
    /// know. For `replay` and `read`, which change nothing, the same as
    /// `Fail`.
    LostReply(LogError<E>),
    /// One byte of one record comes back changed. This breaks the store's
    /// contract on purpose.
    Damage {
        /// Which replayed record (from 0); ignored for `read`.
        record: u32,
        /// Which byte, taken modulo the record's length.
        byte: u32,
    },
    /// Replay leaves a record out. This too breaks the contract.
    Omit {
        /// Which replayed record (from 0).
        record: u32,
    },
}

/// A source or store that follows a plan.
pub struct FaultyRecordStore<'p, T, E> {
    inner: T,
    faults: &'p mut FaultPlan<StoreOp, StoreEffect<E>>,
}

impl<'p, T, E: Clone> FaultyRecordStore<'p, T, E> {
    /// Wraps `inner`.
    pub fn new(inner: T, faults: &'p mut FaultPlan<StoreOp, StoreEffect<E>>) -> Self {
        FaultyRecordStore { inner, faults }
    }
}

fn damaged(bytes: &[u8], byte: u32) -> Vec<u8> {
    let mut copy = bytes.to_vec();
    if let Some(at) = (byte as usize).checked_rem(copy.len()) {
        copy[at] ^= 0x41;
    }
    copy
}

impl<'p, S: RecordSource> RecordSource for FaultyRecordStore<'p, S, S::Error>
where
    S::Error: Clone,
{
    type Error = S::Error;
    type Store = FaultyRecordStore<'p, S::Store, S::Error>;

    fn geometry(&self) -> Geometry {
        self.inner.geometry()
    }

    fn limits(&self) -> LogLimits {
        self.inner.limits()
    }

    fn replay(
        self,
        visit: &mut dyn FnMut(Position, Entry<'_>),
    ) -> Result<(Self::Store, Recovery), LogError<S::Error>> {
        let effect = self.faults.next(StoreOp::Replay);
        if let Some(StoreEffect::Fail(e) | StoreEffect::LostReply(e)) = effect {
            return Err(e);
        }
        let mut number = 0;
        let (inner, recovery) = self.inner.replay(&mut |at, entry| {
            let this = number;
            number += 1;
            match effect {
                Some(StoreEffect::Omit { record }) if record == this => {}
                Some(StoreEffect::Damage { record, byte }) if record == this => {
                    let (Entry::Snapshot(bytes) | Entry::Record(bytes)) = entry;
                    let copy = damaged(bytes, byte);
                    match entry {
                        Entry::Snapshot(_) => visit(at, Entry::Snapshot(&copy)),
                        Entry::Record(_) => visit(at, Entry::Record(&copy)),
                    }
                }
                _ => visit(at, entry),
            }
        })?;
        let store = FaultyRecordStore {
            inner,
            faults: self.faults,
        };
        Ok((store, recovery))
    }
}

impl<T: RecordStore> RecordStore for FaultyRecordStore<'_, T, T::Error>
where
    T::Error: Clone,
{
    type Error = T::Error;

    fn append(&mut self, record: &[u8]) -> Result<Position, LogError<T::Error>> {
        match self.faults.next(StoreOp::Append) {
            Some(StoreEffect::Fail(e)) => Err(e),
            Some(StoreEffect::LostReply(e)) => {
                self.inner.append(record)?;
                Err(e)
            }
            _ => self.inner.append(record),
        }
    }

    fn read(&mut self, at: Position, out: &mut Vec<u8>) -> Result<(), LogError<T::Error>> {
        match self.faults.next(StoreOp::Read) {
            Some(StoreEffect::Fail(e) | StoreEffect::LostReply(e)) => Err(e),
            Some(StoreEffect::Damage { byte, .. }) => {
                self.inner.read(at, out)?;
                *out = damaged(out, byte);
                Ok(())
            }
            _ => self.inner.read(at, out),
        }
    }

    fn compact(
        &mut self,
        source: &mut dyn SnapshotSource<T::Error>,
    ) -> Result<(), LogError<T::Error>> {
        match self.faults.next(StoreOp::Compact) {
            Some(StoreEffect::Fail(e)) => Err(e),
            Some(StoreEffect::LostReply(e)) => {
                self.inner.compact(source)?;
                Err(e)
            }
            Some(StoreEffect::Damage { record, byte }) => {
                // The old records read while compacting are damaged.
                let mut wrapped = DamagedSource {
                    inner: source,
                    record,
                    byte,
                };
                self.inner.compact(&mut wrapped)
            }
            _ => self.inner.compact(source),
        }
    }

    fn free_bytes(&self) -> u64 {
        self.inner.free_bytes()
    }
}

/// A snapshot source whose view of old records has one damaged byte.
struct DamagedSource<'a, E> {
    inner: &'a mut dyn SnapshotSource<E>,
    record: u32,
    byte: u32,
}

struct DamagedReader<'a, E> {
    inner: &'a mut dyn RecordReader<E>,
    record: &'a mut u32,
    byte: u32,
}

impl<E> RecordReader<E> for DamagedReader<'_, E> {
    fn read(&mut self, at: Position, out: &mut Vec<u8>) -> Result<(), LogError<E>> {
        self.inner.read(at, out)?;
        if *self.record == 0 {
            *out = damaged(out, self.byte);
        }
        *self.record = self.record.wrapping_sub(1);
        Ok(())
    }
}

impl<E> SnapshotSource<E> for DamagedSource<'_, E> {
    fn next(
        &mut self,
        old: &mut dyn RecordReader<E>,
        out: &mut Vec<u8>,
    ) -> Result<bool, LogError<E>> {
        let mut reader = DamagedReader {
            inner: old,
            record: &mut self.record,
            byte: self.byte,
        };
        self.inner.next(&mut reader, out)
    }

    fn placed(&mut self, at: Position) {
        self.inner.placed(at);
    }
}
