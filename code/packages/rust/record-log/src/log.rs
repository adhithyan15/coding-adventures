//! The log itself: open, append, read, compact.

use alloc::vec;
use alloc::vec::Vec;

use crate::crc::Crc32;
use crate::format::{self, Head, Header, FLAG_FIRST, FLAG_SALVAGED, FLAG_SNAPSHOT, HEAD_LEN};
use crate::format::{HeaderRead, HEADER_LEN, KIND_DATA, KIND_MARK, KIND_SNAP_END, KIND_SNAP_PART};
use crate::medium::LogMedium;
use crate::recovery::{analyze, newest_lsn, reusable_mark, unfinished_snapshot, Analysis, Segment};
use crate::segment::{Found, Layout, Policy, Reader};

/// What the user of a log chooses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LogLimits {
    /// Largest payload [`Log::append`] accepts.
    pub max_record: u32,
    /// Free segments that `append` leaves for [`Log::compact`].
    pub reserve_segments: u16,
}

/// Log sequence number: strictly increasing.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Lsn(pub u64);

/// Where a record is. Valid until the next compaction.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Position {
    /// The record's sequence number.
    pub lsn: Lsn,
    /// The segment holding it.
    pub segment: u16,
    /// Its offset in that segment.
    pub offset: u32,
}

/// One replayed record.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Entry<'a> {
    /// Part of the newest snapshot.
    Snapshot(&'a [u8]),
    /// A record appended after it.
    Record(&'a [u8]),
}

/// What `open` found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Recovery {
    /// Entries passed to the visitor.
    pub records: u64,
    /// The state the log was left in.
    pub tail: Tail,
    /// Bytes that are not part of the log any more.
    pub discarded_bytes: u32,
    /// [`Log::open_salvage`] has cut records from this log and the caller has
    /// appended none since. Any number of records may be missing.
    pub salvaged: bool,
}

/// How the log ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tail {
    /// Nothing was half done.
    Clean,
    /// An interrupted last write was discarded, and no record has been
    /// appended since. Every `open` repeats this until one has.
    Torn,
    /// An interrupted compaction was discarded; the old state stands.
    AbandonedSnapshot,
}

/// Why an operation failed. `E` is the medium's error.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LogError<E> {
    /// The medium failed.
    Medium(E),
    /// Damage that is not an interrupted last write.
    Corrupt {
        /// Segment with the damage.
        segment: u16,
        /// Offset of the damage.
        offset: u32,
    },
    /// Non-erased bytes that are not a log.
    Unformatted,
    /// A log written by a newer format.
    VersionUnsupported(u16),
    /// The payload exceeds `max_record`.
    TooLarge,
    /// No room (or no sequence numbers) left.
    Full,
    /// An earlier write failed; reopen.
    Poisoned,
    /// The geometry and limits cannot work together.
    BadGeometry,
    /// No record at that position.
    BadPosition,
}

/// Reads records by position.
pub trait RecordReader<E> {
    /// Replaces `out` with the payload of the record at `at`.
    fn read(&mut self, at: Position, out: &mut Vec<u8>) -> Result<(), LogError<E>>;
}

/// The live state, one record at a time, for [`Log::compact`].
pub trait SnapshotSource<E> {
    /// Fills `out` with the next snapshot record; `Ok(false)` when done. May
    /// read old records through `old`.
    fn next(
        &mut self,
        old: &mut dyn RecordReader<E>,
        out: &mut Vec<u8>,
    ) -> Result<bool, LogError<E>>;

    /// Where the record just produced was written. The position is valid only
    /// if the compaction returns `Ok`; its number may otherwise be issued again
    /// if the log is opened again before any segment start or append.
    fn placed(&mut self, at: Position);
}

/// An open log. See the crate documentation.
pub struct Log<M: LogMedium> {
    medium: M,
    limits: LogLimits,
    layout: Layout,
    policy: Policy,
    /// Per segment: its header and the end of its records; `None` is erased.
    segments: Vec<Option<(Header, u32)>>,
    newest: Option<u16>,
    /// Whether the newest segment is erased past its end.
    appendable: bool,
    next_lsn: u64,
    /// Salvaged, and nothing appended by the caller since. New segments are
    /// flagged while this holds.
    salvaged: bool,
    poisoned: bool,
}

type Visitor<'v> = &'v mut dyn FnMut(Position, Entry<'_>);

impl<M: LogMedium> Log<M> {
    /// Recovers the log on `medium`, replaying every live record into `visit`.
    ///
    /// Damage that is not an interrupted last write is
    /// [`LogError::Corrupt`]; nothing is then replayed or changed.
    pub fn open(
        medium: M,
        limits: LogLimits,
        visit: Visitor<'_>,
    ) -> Result<(Self, Recovery), LogError<M::Error>> {
        Self::open_with(medium, limits, visit, Policy::SOUND)
    }

    /// Explicit and lossy: keeps the longest valid prefix of a damaged log and
    /// reports how much was dropped. A log whose beginning is lost has an empty
    /// valid prefix.
    ///
    /// Before anything is erased, a segment header flagged `SALVAGED` is
    /// written and synced, so that [`Recovery::salvaged`] stays true, across any
    /// crash, until the caller's next [`Log::append`]. That needs one free
    /// segment; without it the answer is [`LogError::Full`] and the medium is
    /// unchanged.
    pub fn open_salvage(
        mut medium: M,
        limits: LogLimits,
        visit: Visitor<'_>,
    ) -> Result<(Self, Recovery), LogError<M::Error>> {
        let dropped = Self::repair(&mut medium, limits)?;
        let (log, mut recovery) = Self::open_with(medium, limits, visit, Policy::SOUND)?;
        recovery.discarded_bytes = recovery.discarded_bytes.saturating_add(dropped);
        Ok((log, recovery))
    }

    /// Makes a damaged medium one that `open` accepts.
    ///
    /// ```text
    ///   1. sync every kept segment (the marker will point at the last one)
    ///   2. write and sync a SALVAGED header, then a mark record   <- from here
    ///   3. close a snapshot that has lost its end                    on, no
    ///   4. erase what is being dropped, newest first        successful open is
    ///                                                                unmarked
    /// ```
    fn repair(medium: &mut M, limits: LogLimits) -> Result<u32, LogError<M::Error>> {
        let layout = Self::layout(medium, limits)?;
        let mut reader = Reader {
            medium: &mut *medium,
            layout,
            policy: Policy::SOUND,
            hidden: None,
        };
        let mut analysis = analyze(&mut reader, true)?;
        if !analysis.damaged && !analysis.surplus_headers {
            return Ok(0);
        }
        let mut dropped = analysis.discarded_bytes;
        for &index in &analysis.erase {
            dropped += u64::from(reader.used_end(index, 0)?.unwrap_or(0));
        }
        if let Some(&last) = analysis.kept.last() {
            let beyond = reader.used_end(last.index, last.end)?;
            dropped += u64::from(beyond.map_or(0, |used| used - last.end));
        }
        // Everything readable counts as issued, the dropped records included.
        let target = analysis.last_lsn.max(newest_lsn(&mut reader)?);
        // `Full` must leave the medium as it was, so make sure now that there
        // is a number for the mark, one for a closing `SNAP_END`, and one more.
        target.checked_add(3).ok_or(LogError::Full)?;
        sync_all(reader.medium, &analysis.kept)?;
        // A reused mark must remember as far as `target`; a torn one cannot be
        // written to again.
        let mut mark = Self::existing_mark(&mut reader, &analysis)?;
        if mark == Mark::Sealed && target > analysis.kept_lsn {
            mark = match analysis.kept.last() {
                Some(&last)
                    if Self::has_room(layout, last.end, 1 + u32::from(analysis.close_snapshot))
                        && reader.used_end(last.index, last.end)?.is_none() =>
                {
                    Mark::HeaderOnly
                }
                _ => Mark::Missing,
            };
        }
        analysis.last_lsn = target;
        if mark == Mark::Missing {
            Self::write_marker(&mut reader, &mut analysis)?;
        }
        if mark != Mark::Sealed {
            Self::append_to_last(medium, limits, layout, &mut analysis, KIND_MARK)?;
        }
        if analysis.close_snapshot {
            Self::append_to_last(medium, limits, layout, &mut analysis, KIND_SNAP_END)?;
        }
        for &index in &analysis.erase {
            medium.erase(index).map_err(LogError::Medium)?;
        }
        Ok(u32::try_from(dropped).unwrap_or(u32::MAX))
    }

    /// Do this many empty records fit from `at`?
    fn has_room(layout: Layout, mut at: u32, records: u32) -> bool {
        (0..records).all(|_| {
            let size = layout.extent(at, 0);
            at += size.unwrap_or(0);
            size.is_some()
        })
    }

    /// How much of the mark an earlier, interrupted salvage left at the end of
    /// the kept log. Any byte after its header seals it, torn or not.
    fn existing_mark(
        reader: &mut Reader<'_, M>,
        analysis: &Analysis,
    ) -> Result<Mark, LogError<M::Error>> {
        let layout = reader.layout;
        let Some(&last) = analysis.kept.last() else {
            return Ok(Mark::Missing);
        };
        if !reusable_mark(reader, &last)? {
            return Ok(Mark::Missing);
        }
        // A snapshot still to be closed needs clean room for its end.
        if analysis.close_snapshot
            && (layout.extent(last.end, 0).is_none()
                || reader.used_end(last.index, last.end)?.is_some())
        {
            return Ok(Mark::Missing);
        }
        Ok(if reader.used_end(last.index, layout.first)?.is_none() {
            Mark::HeaderOnly
        } else {
            Mark::Sealed
        })
    }

    /// Appends an empty record of `kind` to the last kept segment, while other
    /// segments may still be waiting to be erased.
    fn append_to_last(
        medium: &mut M,
        limits: LogLimits,
        layout: Layout,
        analysis: &mut Analysis,
        kind: u8,
    ) -> Result<(), LogError<M::Error>> {
        let mut log =
            Log::<&mut M>::assemble(&mut *medium, limits, layout, Policy::SOUND, analysis, true)?;
        let at = log.write_in_place(kind, &[])?;
        analysis.last_lsn = at.lsn.0;
        if let Some(last) = analysis.kept.last_mut() {
            last.end = layout
                .extent(at.offset, 0)
                .map_or(last.end, |n| at.offset + n);
            last.has_records |= kind != KIND_MARK;
        }
        Ok(())
    }

    /// Writes the `SALVAGED` header after the last kept segment, in a segment
    /// that is erased now, and adds it to the analysis.
    fn write_marker(
        reader: &mut Reader<'_, M>,
        analysis: &mut Analysis,
    ) -> Result<(), LogError<M::Error>> {
        let layout = reader.layout;
        let count = u32::from(layout.geometry.segments);
        let last = analysis.kept.last().copied();
        let after = last.map_or(0, |s| u32::from(s.index) + 1);
        let mut free = None;
        for step in 0..count {
            let index = ((after + step) % count) as u16;
            if reader.used_end(index, 0)?.is_none() {
                free = Some(index);
                break;
            }
        }
        // Before the first mutation, which may be the erase below.
        let generation = match last {
            Some(s) => s.header.generation,
            // No valid prefix: any unused number will do.
            None => Self::newest_generation(reader)?,
        }
        .checked_add(1)
        .ok_or(LogError::Full)?;
        let index = match free {
            Some(index) => index,
            None => {
                // The remnant of an interrupted segment creation (perhaps of
                // this very header) holds nothing of the log. It may be reused
                // if erasing it cannot by itself make the log acceptable.
                // So may a snapshot that was never finished, which is being
                // dropped anyway, under the same condition.
                let spare = match analysis
                    .unfinished
                    .first()
                    .copied()
                    .filter(|_| analysis.unfinished.len() == 1 || analysis.damaged)
                {
                    Some(remnant) => remnant,
                    None => unfinished_snapshot(reader, &analysis.erase)?.ok_or(LogError::Full)?,
                };
                reader.medium.erase(spare).map_err(LogError::Medium)?;
                spare
            }
        };
        let flags = if analysis.close_snapshot {
            FLAG_SNAPSHOT | FLAG_SALVAGED
        } else {
            FLAG_SALVAGED
        };
        let header = Header {
            flags,
            generation,
            prev_generation: last.map_or(0, |s| s.header.generation),
            prev_valid_end: last.map_or(0, |s| s.end),
            lsn_floor: analysis.last_lsn,
        };
        let mut bytes = vec![0u8; layout.first as usize];
        let encoded = header.encode();
        bytes[..encoded.len()].copy_from_slice(&encoded);
        reader
            .medium
            .append(index, 0, &bytes)
            .map_err(LogError::Medium)?;
        reader.medium.sync(index).map_err(LogError::Medium)?;
        analysis.erase.retain(|&i| i != index);
        analysis.kept.push(Segment {
            index,
            header,
            end: layout.first,
            has_data: false,
            has_records: false,
        });
        Ok(())
    }

    /// The highest generation any valid header carries.
    fn newest_generation(reader: &mut Reader<'_, M>) -> Result<u64, LogError<M::Error>> {
        let mut newest = 0;
        for index in 0..reader.layout.geometry.segments {
            let mut bytes = [0u8; HEADER_LEN];
            reader.read(index, 0, &mut bytes)?;
            if let HeaderRead::Valid(header) = format::decode_header(&bytes) {
                newest = newest.max(header.generation);
            }
        }
        Ok(newest)
    }

    fn layout(medium: &M, limits: LogLimits) -> Result<Layout, LogError<M::Error>> {
        let geometry = medium.geometry();
        Layout::new(geometry, limits.max_record)
            .filter(|_| limits.reserve_segments < geometry.segments)
            .ok_or(LogError::BadGeometry)
    }

    /// Builds the in-memory picture from an analysis.
    fn assemble<N: LogMedium>(
        medium: N,
        limits: LogLimits,
        layout: Layout,
        policy: Policy,
        analysis: &Analysis,
        appendable: bool,
    ) -> Result<Log<N>, LogError<N::Error>> {
        let mut segments = vec![None; usize::from(layout.geometry.segments)];
        for s in &analysis.kept {
            segments[usize::from(s.index)] = Some((s.header, s.end));
        }
        let last_lsn = if policy.resume_lsn {
            analysis.last_lsn
        } else {
            0
        };
        Ok(Log {
            medium,
            limits,
            layout,
            policy,
            segments,
            newest: analysis.kept.last().map(|s| s.index),
            appendable,
            next_lsn: last_lsn.checked_add(1).ok_or(LogError::Full)?,
            salvaged: analysis.salvaged,
            poisoned: false,
        })
    }

    pub(crate) fn open_with(
        mut medium: M,
        limits: LogLimits,
        visit: Visitor<'_>,
        policy: Policy,
    ) -> Result<(Self, Recovery), LogError<M::Error>> {
        let layout = Self::layout(&medium, limits)?;
        let mut reader = Reader {
            medium: &mut medium,
            layout,
            policy,
            hidden: None,
        };
        let mut analysis = analyze(&mut reader, false)?;
        // What is erased below is chosen by what was just read, and some of
        // that may exist only in a cache (a process died between an append and
        // its sync). Make every segment the decision rests on durable first.
        // A salvage may have died between its header and its mark record.
        // Write the record, in place, before anything is erased on the
        // header's word. `open` never starts a segment.
        let bare = match analysis.kept.last() {
            Some(&last) => {
                analysis.salvaged
                    && last.header.is_salvaged()
                    && last.end == layout.first
                    && reader.used_end(last.index, last.end)?.is_none()
            }
            None => false,
        };
        // `Full` must leave the medium as it was.
        analysis
            .last_lsn
            .checked_add(1 + u64::from(bare))
            .ok_or(LogError::Full)?;
        sync_all(reader.medium, &analysis.kept)?;
        if bare {
            Self::append_to_last(&mut medium, limits, layout, &mut analysis, KIND_MARK)?;
        }
        let mut reader = Reader {
            medium: &mut medium,
            layout,
            policy,
            hidden: None,
        };
        for &index in &analysis.erase {
            reader.medium.erase(index).map_err(LogError::Medium)?;
        }
        let mut appendable = false;
        if let Some(last) = analysis.kept.last() {
            appendable =
                !policy.leave_torn_segment || reader.used_end(last.index, last.end)?.is_none();
        }
        let records = replay(&mut reader, &analysis.kept, visit)?;
        let log = Self::assemble(medium, limits, layout, policy, &analysis, appendable)?;
        // An unanswered discard outranks an abandoned snapshot: reporting the
        // latter would let a guarding user append without its hold.
        let tail = if analysis.unanswered_discard {
            Tail::Torn
        } else if analysis.abandoned_snapshot {
            Tail::AbandonedSnapshot
        } else if analysis.torn {
            Tail::Torn
        } else {
            Tail::Clean
        };
        let recovery = Recovery {
            records,
            tail,
            discarded_bytes: u32::try_from(analysis.discarded_bytes).unwrap_or(u32::MAX),
            salvaged: analysis.salvaged,
        };
        Ok((log, recovery))
    }

    /// Gives the medium back.
    pub fn into_medium(self) -> M {
        self.medium
    }

    /// Payload bytes plus overhead that `append` could still accept. An upper
    /// bound: records do not span segments.
    pub fn free_bytes(&self) -> u64 {
        let segment_bytes = self.layout.geometry.segment_bytes;
        let tail = match self.active() {
            Some((_, end)) if self.appendable => u64::from(segment_bytes - end),
            _ => 0,
        };
        let spare = self
            .free_segments()
            .saturating_sub(usize::from(self.limits.reserve_segments));
        tail + spare as u64 * u64::from(segment_bytes - self.layout.first)
    }

    /// Appends a record. It is durable when this returns `Ok`.
    pub fn append(&mut self, record: &[u8]) -> Result<Position, LogError<M::Error>> {
        self.usable()?;
        if record.len() as u64 > u64::from(self.limits.max_record) {
            return Err(LogError::TooLarge);
        }
        let at = self.write_record(KIND_DATA, record, 0, true)?;
        // Durable, and the caller's own: the salvage has been answered.
        self.salvaged = false;
        Ok(at)
    }

    /// Replaces `out` with the payload of the record at `at`.
    pub fn read(&mut self, at: Position, out: &mut Vec<u8>) -> Result<(), LogError<M::Error>> {
        self.usable()?;
        let unit = u32::from(self.layout.geometry.write_unit);
        let (header, _) = self
            .segments
            .get(usize::from(at.segment))
            .copied()
            .flatten()
            .filter(|&(_, end)| {
                at.offset >= self.layout.first && at.offset < end && at.offset.is_multiple_of(unit)
            })
            .ok_or(LogError::BadPosition)?;
        let mut reader = Reader {
            medium: &mut self.medium,
            layout: self.layout,
            policy: self.policy,
            hidden: None,
        };
        match reader.record(at.segment, header.generation, at.offset)? {
            Found::Record { head, .. }
                if head.lsn == at.lsn.0 && matches!(head.kind, KIND_DATA | KIND_SNAP_PART) =>
            {
                reader.payload(at.segment, at.offset, head.length, out)
            }
            Found::Bad { size: Some(_) } => Err(LogError::Corrupt {
                segment: at.segment,
                offset: at.offset,
            }),
            _ => Err(LogError::BadPosition),
        }
    }

    /// Writes the live state from `source` as a snapshot, then erases the old
    /// segments. A crash leaves either the old log or the new one.
    ///
    /// Any failure after the first write poisons the log; reopening restores
    /// the state from before the call. `Position`s from before a successful
    /// compaction are invalid.
    pub fn compact(
        &mut self,
        source: &mut dyn SnapshotSource<M::Error>,
    ) -> Result<(), LogError<M::Error>> {
        self.usable()?;
        let mut old: Vec<(u64, u16)> = (0..self.layout.geometry.segments)
            .filter_map(|i| self.segments[usize::from(i)].map(|(h, _)| (h.generation, i)))
            .collect();
        old.sort_unstable_by(|a, b| b.cmp(a)); // newest first

        let mut started = false;
        let result = self.write_snapshot(source, &old, &mut started);
        if result.is_err() && started && self.policy.poison_on_error {
            self.poisoned = true;
        }
        result
    }

    fn write_snapshot(
        &mut self,
        source: &mut dyn SnapshotSource<M::Error>,
        old: &[(u64, u16)],
        started: &mut bool,
    ) -> Result<(), LogError<M::Error>> {
        let mut out = Vec::new();
        loop {
            out.clear();
            if !source.next(self, &mut out)? {
                break;
            }
            if out.len() as u64 > u64::from(self.limits.max_record) {
                return Err(LogError::TooLarge);
            }
            self.begin_snapshot(started)?;
            let at = self.write_record(KIND_SNAP_PART, &out, FLAG_SNAPSHOT, false)?;
            source.placed(at);
        }
        self.begin_snapshot(started)?;
        if !self.policy.erase_after_snapshot_end {
            self.erase_segments(old)?;
        }
        self.write_record(KIND_SNAP_END, &[], FLAG_SNAPSHOT, false)?;
        if self.policy.erase_after_snapshot_end {
            self.erase_segments(old)?;
        }
        Ok(())
    }

    /// A snapshot always begins in a fresh segment.
    fn begin_snapshot(&mut self, started: &mut bool) -> Result<(), LogError<M::Error>> {
        if !*started {
            // No free segment, or no number for the first record: say so before
            // a header is written.
            if self.free_segments() == 0 || self.next_lsn == u64::MAX {
                return Err(LogError::Full);
            }
            *started = true;
            self.start_segment(FLAG_SNAPSHOT | FLAG_FIRST, false)?;
        }
        Ok(())
    }

    fn erase_segments(&mut self, old: &[(u64, u16)]) -> Result<(), LogError<M::Error>> {
        for &(_, index) in old {
            let erased = self.medium.erase(index);
            self.check(erased)?;
            self.segments[usize::from(index)] = None;
        }
        Ok(())
    }

    fn usable(&self) -> Result<(), LogError<M::Error>> {
        if self.poisoned {
            Err(LogError::Poisoned)
        } else {
            Ok(())
        }
    }

    /// After a failed write or sync nobody knows what the medium holds.
    fn check(&mut self, result: Result<(), M::Error>) -> Result<(), LogError<M::Error>> {
        result.map_err(|e| {
            self.poisoned = self.policy.poison_on_error;
            LogError::Medium(e)
        })
    }

    /// Append then sync: at most one append is ever unsynced.
    fn put(&mut self, seg: u16, offset: u32, data: &[u8]) -> Result<(), LogError<M::Error>> {
        let written = self.medium.append(seg, offset, data);
        self.check(written)?;
        if self.policy.sync_appends {
            let synced = self.medium.sync(seg);
            self.check(synced)?;
        }
        Ok(())
    }

    fn active(&self) -> Option<(Header, u32)> {
        self.newest.and_then(|i| self.segments[usize::from(i)])
    }

    fn free_segments(&self) -> usize {
        self.segments.iter().filter(|s| s.is_none()).count()
    }

    /// Starts the next segment in a free one, taken in rotation so that wear
    /// is spread.
    fn start_segment(&mut self, flags: u16, keep_reserve: bool) -> Result<(), LogError<M::Error>> {
        let reserve = if keep_reserve {
            usize::from(self.limits.reserve_segments)
        } else {
            0
        };
        if self.free_segments() <= reserve {
            return Err(LogError::Full);
        }
        let count = u32::from(self.layout.geometry.segments);
        let after = self.newest.map_or(0, |i| u32::from(i) + 1);
        let index = (0..count)
            .map(|step| ((after + step) % count) as u16)
            .find(|&i| self.segments[usize::from(i)].is_none())
            .ok_or(LogError::Full)?;
        let previous = self.active();
        let prev_generation = previous.map_or(0, |(h, _)| h.generation);
        let salvaged = if self.salvaged { FLAG_SALVAGED } else { 0 };
        let header = Header {
            flags: flags | salvaged,
            generation: prev_generation.checked_add(1).ok_or(LogError::Full)?,
            prev_generation,
            prev_valid_end: previous.map_or(0, |(_, end)| end),
            lsn_floor: self.next_lsn - 1,
        };
        let mut bytes = vec![0u8; self.layout.first as usize];
        let encoded = header.encode();
        bytes[..encoded.len()].copy_from_slice(&encoded);
        self.put(index, 0, &bytes)?;
        self.segments[usize::from(index)] = Some((header, self.layout.first));
        self.newest = Some(index);
        self.appendable = true;
        Ok(())
    }

    /// Where a record of this length would go without starting a segment:
    /// `(generation, offset, size)`.
    fn place(&self, length: usize) -> Option<(u64, u32, u32)> {
        let (header, end) = self.active().filter(|_| self.appendable)?;
        let size = self.layout.extent(end, length as u64)?;
        Some((header.generation, end, size))
    }

    /// Writes one record in the newest segment, or answers `Full`: never starts
    /// a segment.
    fn write_in_place(&mut self, kind: u8, payload: &[u8]) -> Result<Position, LogError<M::Error>> {
        let place = self.place(payload.len()).ok_or(LogError::Full)?;
        self.write_at(place, kind, payload)
    }

    /// Writes one record, starting a segment with `flags` if it does not fit.
    fn write_record(
        &mut self,
        kind: u8,
        payload: &[u8],
        flags: u16,
        keep_reserve: bool,
    ) -> Result<Position, LogError<M::Error>> {
        // No number, no new segment.
        self.next_lsn.checked_add(1).ok_or(LogError::Full)?;
        let place = match self.place(payload.len()) {
            Some(place) => place,
            None => {
                self.start_segment(flags, keep_reserve)?;
                // `max_record` was checked against an empty segment.
                self.place(payload.len()).ok_or(LogError::TooLarge)?
            }
        };
        self.write_at(place, kind, payload)
    }

    fn write_at(
        &mut self,
        (generation, offset, size): (u64, u32, u32),
        kind: u8,
        payload: &[u8],
    ) -> Result<Position, LogError<M::Error>> {
        let lsn = self.next_lsn;
        let next_lsn = lsn.checked_add(1).ok_or(LogError::Full)?;
        let segment = self.newest.ok_or(LogError::Full)?;

        let head = format::encode_head(
            self.policy.crc_generation(generation),
            Head {
                length: payload.len() as u32,
                kind,
                lsn,
            },
        );
        let crc = Crc32::new().update(&head).update(payload).finish();
        let mut bytes = vec![0u8; size as usize];
        bytes[..HEAD_LEN].copy_from_slice(&head);
        let body_end = HEAD_LEN + payload.len();
        bytes[HEAD_LEN..body_end].copy_from_slice(payload);
        bytes[body_end..body_end + 4].copy_from_slice(&crc.to_le_bytes());
        self.put(segment, offset, &bytes)?;

        if let Some(slot) = self.segments[usize::from(segment)].as_mut() {
            slot.1 = offset + size;
        }
        self.next_lsn = next_lsn;
        Ok(Position {
            lsn: Lsn(lsn),
            segment,
            offset,
        })
    }
}

impl<M: LogMedium> RecordReader<M::Error> for Log<M> {
    fn read(&mut self, at: Position, out: &mut Vec<u8>) -> Result<(), LogError<M::Error>> {
        Log::read(self, at, out)
    }
}

/// What is at the end of the kept log that could serve as the salvage mark.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// Nothing: a header and a mark record are needed.
    Missing,
    /// A flagged header with nothing after it: the record is needed.
    HeaderOnly,
    /// A flagged header with bytes after it.
    Sealed,
}

/// Syncs every segment of the recovered log.
fn sync_all<M: LogMedium>(medium: &mut M, kept: &[Segment]) -> Result<(), LogError<M::Error>> {
    for s in kept {
        medium.sync(s.index).map_err(LogError::Medium)?;
    }
    Ok(())
}

/// Passes every record of the recovered log to `visit`.
fn replay<M: LogMedium>(
    reader: &mut Reader<'_, M>,
    kept: &[Segment],
    visit: Visitor<'_>,
) -> Result<u64, LogError<M::Error>> {
    let mut records = 0;
    let mut payload = Vec::new();
    for s in kept {
        let mut offset = reader.layout.first;
        while offset < s.end {
            match reader.record(s.index, s.header.generation, offset)? {
                Found::Record { head, size } => {
                    if matches!(head.kind, KIND_DATA | KIND_SNAP_PART) {
                        reader.payload(s.index, offset, head.length, &mut payload)?;
                        let position = Position {
                            lsn: Lsn(head.lsn),
                            segment: s.index,
                            offset,
                        };
                        let entry = if head.kind == KIND_DATA {
                            Entry::Record(&payload)
                        } else {
                            Entry::Snapshot(&payload)
                        };
                        visit(position, entry);
                        records += 1;
                    }
                    offset += size;
                }
                // The analysis checked every record below `end`, so this is a
                // medium that changed while being opened. Skipping it would
                // lose an acknowledged record without a word.
                Found::Bad { .. } | Found::Blank if reader.policy.stop_at_bad_record => {
                    return Err(LogError::Corrupt {
                        segment: s.index,
                        offset,
                    });
                }
                // Only the test-only "step over damage" mutant gets here.
                Found::Bad { size } => {
                    offset += size.unwrap_or(u32::from(reader.layout.geometry.write_unit));
                }
                Found::Blank => offset += u32::from(reader.layout.geometry.write_unit),
            }
        }
    }
    Ok(records)
}
