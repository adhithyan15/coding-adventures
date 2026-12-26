//! A [`Table`] made durable by its own `record-log`.
//!
//! The order of every change is the same, and it is the whole design:
//!
//! ```text
//!   1. check the op is legal and that there will be room for it
//!   2. append it to the log (which syncs)
//!   3. apply it to the table in memory
//!   4. for a new entry, append a commit record
//!   5. answer
//! ```
//!
//! Why step 4? `record-log` cannot tell rot in its very last record from a
//! torn write, and discards it. A commit record behind the entry means that
//! one lost record never takes an acknowledged entry with it: losing the
//! commit changes nothing, and losing a later `Complete` leaves the entry in
//! progress, which is still "do not do it again". For the same reason `open`
//! commits an entry it finds uncommitted (its writer died in between) before
//! anyone can be answered from it.
//!
//! # Lost records
//!
//! A salvaged log may be missing any number of records, and a torn one its
//! last. Either way an absent key proves nothing, so `open`'s first append is
//! an `Op::Hold` naming the cause, and absent keys answer [`Begin::Held`]
//! until a person releases every cause held: [`Store::clear_torn_hold`],
//! [`Store::clear_salvage_hold`]. The cause must be written down, because the
//! append itself ends the log's own warning. The hold is set in memory before it is
//! written: if the append needs a compaction first, the snapshot carries it,
//! so the warning is never traded for nothing.
//!
//! A crash before step 2 completes changes nothing anyone was told about; a
//! crash after it is repaired by replay. If step 2 *fails*, the record may or
//! may not be on the medium, so the store stops answering until reopened.
//!
//! # Room
//!
//! `record-log` can only promise that a compaction succeeds if the snapshot
//! fits in its reserved segments. So the store keeps that true: a new entry is
//! refused unless the snapshot, with every unfinished entry counted at its
//! largest possible completed size, still fits.

use alloc::vec::Vec;

use record_log::{
    Entry, Geometry, Log, LogError, LogLimits, LogMedium, LogSource, Position, RecordReader,
    RecordSource, RecordStore, SnapshotSource, Tail,
};

use crate::codec::{decode_op, encode_op, OpError, HOLD_LEN, MAX_OP_LEN};
use crate::table::{IdemError, Op, Retention, Switches, Table};
use crate::types::{Begin, Fingerprint, HoldCause, Key, Note, Outcome};

/// Why a store operation failed. `E` is the medium's error.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StoreError<E> {
    /// The log failed. Whether the change happened is unknown.
    Log(LogError<E>),
    /// The op is not legal; nothing changed. `Full` also means "no room".
    Idem(IdemError),
    /// A stored record is not an op (or does not follow from those before it).
    BadRecord(OpError),
    /// The limits cannot keep the space promise.
    BadConfig,
}

/// Header size and record overhead of the `record-log` format (DQ00).
const HEADER: u64 = 40;
const OVERHEAD: u64 = 24;

/// Whether records of these lengths are sure to fit in `reserve` segments.
///
/// Records do not span segments, and the order of a snapshot changes as
/// requests complete, so the bound must hold for **any** order. Two do, and
/// the smaller is used. With `L` the largest record and `C` the room in a
/// segment:
///
/// * every segment but the last holds at least `C / L` records; and
/// * every segment but the last is filled past `C - L`.
fn fits(lengths: impl Iterator<Item = usize>, geometry: Geometry, reserve: u16) -> bool {
    let unit = u64::from(geometry.write_unit).max(1);
    let extent = |len: u64| (OVERHEAD + len).next_multiple_of(unit);
    let capacity = u64::from(geometry.segment_bytes).saturating_sub(HEADER.next_multiple_of(unit));
    // Room for both holds is always set aside, so that taking one never needs
    // any. A snapshot writes them first: they take from the first segment.
    let holds = 2 * extent(HOLD_LEN as u64);
    // The snapshot's own end marker is a record too.
    let marker = extent(0);
    let (mut count, mut total, mut largest) = (1u64, holds + marker, marker);
    for len in lengths {
        let size = extent(len as u64);
        count += 1;
        total = total.saturating_add(size);
        largest = largest.max(size);
    }
    if largest > capacity {
        return false;
    }
    let first = capacity.saturating_sub(holds) / largest;
    let by_count = 1 + count.saturating_sub(first).div_ceil(capacity / largest);
    let by_bytes = total / (capacity - largest + 1) + 1;
    by_count.min(by_bytes) <= u64::from(reserve)
}

/// A durable idempotency table. See the crate documentation.
///
/// `S` is the log it writes: [`record_log::Log`] on a medium, or anything else
/// that implements [`RecordStore`].
pub struct Store<S: RecordStore> {
    log: S,
    table: Table,
    geometry: Geometry,
    reserve: u16,
    poisoned: bool,
}

/// The table, one op at a time, for compaction.
struct Snapshot<I>(I);

impl<E, I: Iterator<Item = Op>> SnapshotSource<E> for Snapshot<I> {
    fn next(
        &mut self,
        _old: &mut dyn RecordReader<E>,
        out: &mut Vec<u8>,
    ) -> Result<bool, LogError<E>> {
        Ok(self.0.next().is_some_and(|op| {
            encode_op(&op, out);
            true
        }))
    }

    fn placed(&mut self, _at: Position) {}
}

/// What opening answers.
type Opened<S> = Result<Store<S>, StoreError<<S as RecordStore>::Error>>;

impl<M: LogMedium> Store<Log<M>> {
    /// Recovers the table from `medium`.
    pub fn open(medium: M, limits: LogLimits, retention: Retention) -> Opened<Log<M>> {
        Self::open_with(medium, limits, retention, Switches::SOUND)
    }

    pub(crate) fn open_with(
        medium: M,
        limits: LogLimits,
        retention: Retention,
        switches: Switches,
    ) -> Opened<Log<M>> {
        Store::recover(LogSource { medium, limits }, retention, switches)
    }
}

impl<S: RecordStore> Store<S> {
    /// [`open`](Store::open) over any [`RecordSource`].
    pub fn open_on<R: RecordSource<Store = S, Error = S::Error>>(
        source: R,
        retention: Retention,
    ) -> Opened<S> {
        Self::recover(source, retention, Switches::SOUND)
    }

    fn recover<R: RecordSource<Store = S, Error = S::Error>>(
        source: R,
        retention: Retention,
        switches: Switches,
    ) -> Opened<S> {
        let geometry = source.geometry();
        let limits = source.limits();
        let reserve = limits.reserve_segments;
        if u64::from(limits.max_record) < MAX_OP_LEN as u64
            || reserve == 0
            || u32::from(geometry.segments) < 2 * u32::from(reserve) + 1
            || !fits(core::iter::once(MAX_OP_LEN), geometry, reserve)
        {
            return Err(StoreError::BadConfig);
        }
        let mut table = Table::new(retention);
        table.switches = switches;
        let mut bad = None;
        // The key whose entry is the last record, with no commit behind it.
        let mut uncommitted = None;
        let (log, recovery) = source
            .replay(&mut |_, entry| {
                // A snapshot is guarded by its own end marker.
                let (bytes, appended) = match entry {
                    Entry::Snapshot(bytes) => (bytes, false),
                    Entry::Record(bytes) => (bytes, true),
                };
                if bad.is_some() {
                    return;
                }
                match decode_op(bytes) {
                    Ok(op) => {
                        uncommitted = match &op {
                            Op::Begin { key, .. } => Some(key.clone()),
                            Op::Complete { key, .. } if !table.contains(key) => Some(key.clone()),
                            _ => None,
                        }
                        .filter(|_| appended);
                        if let Err(e) = table.replay(&op) {
                            bad = Some(StoreError::Idem(e));
                        }
                    }
                    Err(e) => bad = Some(StoreError::BadRecord(e)),
                }
            })
            .map_err(StoreError::Log)?;
        if let Some(e) = bad {
            return Err(e);
        }
        let mut store = Store {
            log,
            table,
            geometry,
            reserve,
            poisoned: false,
        };
        // A salvage is the worse of the two and covers a tear after it.
        let lost = if recovery.salvaged {
            Some(HoldCause::Salvaged)
        } else {
            (recovery.tail == Tail::Torn).then_some(HoldCause::Torn)
        };
        if let Some(cause) = lost.filter(|_| store.table.switches.honour_loss) {
            // This also leaves an uncommitted entry behind another record.
            let hold = Op::Hold { cause, set: true };
            store.table.replay(&hold).map_err(StoreError::Idem)?;
            store.write(&hold)?;
        } else if let Some(key) = uncommitted {
            store.commit(key)?;
        }
        Ok(store)
    }

    /// The table as it stands, for inspection.
    ///
    /// [`Table::decide`] on it is read-only and permits nothing: only
    /// [`begin`](Store::begin) answering [`Begin::Fresh`] permits an effect.
    /// A poisoned store may be behind its log, so it shows no table at all.
    pub fn table(&self) -> Result<&Table, StoreError<S::Error>> {
        self.usable()?;
        Ok(&self.table)
    }

    /// What this request means. If the answer is [`Begin::Fresh`], that fact
    /// is durable before it is returned; otherwise nothing is written.
    pub fn begin(
        &mut self,
        key: &Key,
        fp: &Fingerprint,
        note: Note,
    ) -> Result<Begin, StoreError<S::Error>> {
        self.usable()?;
        let decision = self.table.decide(key, fp);
        if decision == Begin::Fresh && self.table.switches.record_begin {
            self.record(Op::Begin {
                key: key.clone(),
                fp: *fp,
                note,
            })?;
        }
        Ok(decision)
    }

    /// Records how the request ended.
    pub fn complete(
        &mut self,
        key: &Key,
        fp: &Fingerprint,
        outcome: Outcome,
        at: Option<u64>,
    ) -> Result<(), StoreError<S::Error>> {
        self.record(Op::Complete {
            key: key.clone(),
            fp: *fp,
            outcome,
            at,
        })
    }

    /// Forgets a request in progress that is known to have had no effect.
    pub fn abandon(&mut self, key: &Key) -> Result<(), StoreError<S::Error>> {
        self.record(Op::Abandon { key: key.clone() })
    }

    /// Why records may have been lost, the worst cause first; `None` if
    /// nothing is held. While held, absent keys answer [`Begin::Held`].
    pub fn held(&self) -> Option<HoldCause> {
        self.table.held()
    }

    /// A person has accounted for what a torn write may have cost. A salvage
    /// hold stays. Does nothing if no torn hold is taken.
    ///
    /// A torn hold means at most one record is gone, assuming only the last
    /// write is damaged (DQ00). Damage that covers the last entry and its
    /// commit record together is also reported as torn, so before releasing,
    /// check the effects' own records for every recent request, not for one
    /// effect only. After release a lost key answers [`Begin::Fresh`].
    ///
    /// Call this only on a human decision, never from a retry loop.
    pub fn clear_torn_hold(&mut self) -> Result<(), StoreError<S::Error>> {
        self.release(HoldCause::Torn)
    }

    /// A person has accounted for everything a salvage may have cut. A torn
    /// hold stays. Does nothing if no salvage hold is taken.
    ///
    /// Call this only on a human decision, never from a retry loop.
    pub fn clear_salvage_hold(&mut self) -> Result<(), StoreError<S::Error>> {
        self.release(HoldCause::Salvaged)
    }

    fn release(&mut self, cause: HoldCause) -> Result<(), StoreError<S::Error>> {
        self.record(Op::Hold { cause, set: false })
    }

    /// Removes what retention says is due, one durable record each. Returns
    /// how many entries went.
    pub fn expire(&mut self, now: Option<u64>) -> Result<u32, StoreError<S::Error>> {
        self.usable()?;
        let ops = self.table.expire_ops(now, usize::MAX);
        let mut count = 0;
        for op in ops {
            self.record(op)?;
            count += 1;
        }
        Ok(count)
    }

    /// Rewrites the log as just the live table. Appends do this on their own
    /// when space runs out.
    pub fn compact(&mut self) -> Result<(), StoreError<S::Error>> {
        self.usable()?;
        let result = self.log.compact(&mut Snapshot(self.table.snapshot_ops()));
        result.map_err(|e| {
            self.poisoned = true;
            StoreError::Log(e)
        })
    }

    fn usable(&self) -> Result<(), StoreError<S::Error>> {
        match self.poisoned {
            true => Err(StoreError::Log(LogError::Poisoned)),
            false => Ok(()),
        }
    }

    fn record(&mut self, op: Op) -> Result<(), StoreError<S::Error>> {
        self.usable()?;
        self.table.check(&op).map_err(StoreError::Idem)?;
        if self.table.is_noop(&op) {
            return Ok(());
        }
        // Only a new entry can take room that was not already counted.
        let new_key = match &op {
            Op::Begin { key, .. } | Op::Complete { key, .. } if !self.table.contains(key) => {
                Some(key.clone())
            }
            _ => None,
        };
        if new_key.is_some()
            && !fits(
                self.table.worst_lengths(Some(&op)),
                self.geometry,
                self.reserve,
            )
        {
            return Err(StoreError::Idem(IdemError::Full));
        }
        self.write(&op)?;
        // `check` passed, so this cannot fail.
        self.table.apply(&op).map_err(StoreError::Idem)?;
        // Applied first: a compaction for the commit must keep the entry.
        if let Some(key) = new_key {
            self.commit(key)?;
        }
        Ok(())
    }

    fn commit(&mut self, key: Key) -> Result<(), StoreError<S::Error>> {
        match self.table.switches.commit {
            true => self.write(&Op::Commit { key }),
            false => Ok(()),
        }
    }

    /// One durable record. A failure other than `Full` leaves the outcome
    /// unknown, so it poisons the store.
    fn write(&mut self, op: &Op) -> Result<(), StoreError<S::Error>> {
        let mut bytes = Vec::new();
        encode_op(op, &mut bytes);
        let mut result = self.log.append(&bytes);
        if matches!(result, Err(LogError::Full)) {
            // Nothing was written; make room and try once more.
            self.compact()?;
            result = self.log.append(&bytes);
        }
        if let Err(e) = result {
            self.poisoned = true;
            return Err(StoreError::Log(e));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The space promise counts the header the log really writes. One longest
    /// op and the end marker need two 390-byte extents, after a 40-byte header
    /// and two 29-byte holds in the first segment.
    #[test]
    fn the_space_bound_counts_the_segment_header() {
        let segment = |segment_bytes| Geometry {
            segments: 3,
            segment_bytes,
            erased: 0xFF,
            write_unit: 1,
        };
        let one = || core::iter::once(MAX_OP_LEN);
        assert!(fits(one(), segment(878), 1));
        assert!(!fits(one(), segment(877), 1));
    }
}
