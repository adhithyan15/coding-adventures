//! Working out what a medium holds, without changing it.
//!
//! [`analyze`] decides which segments are the log, where each one's valid data
//! ends and which segments must be erased. Nothing is erased or replayed until
//! the whole answer is known, so a log that turns out to be damaged is left
//! exactly as it was found.
//!
//! ## Torn or damaged?
//!
//! Only one append is ever unsynced, so a crash can spoil only the last one.
//!
//! ```text
//!   [ good ][ good ][ half a record ]            torn: drop it
//!   [ good ][ bad  ][ good, newer LSN ]          damage: refuse (Corrupt)
//! ```
//!
//! ## Which segments are the log?
//!
//! The newest *complete* snapshot and everything after it, or, if there is no
//! snapshot, everything from the first segment ever written. Compaction erases
//! the old segments newest first, and only after `SNAP_END` is durable. So an
//! unfinished snapshot whose predecessor is missing cannot be an interrupted
//! compaction: its `SNAP_END` has been damaged.
//!
//! ## Is it salvaged?
//!
//! [`Log::open_salvage`](crate::Log::open_salvage) writes a header flagged
//! `SALVAGED` before it erases anything, and every segment started until the
//! caller's next `append` carries the flag too. So the log is salvaged if no
//! data record follows the newest flagged header. Two things cannot follow a
//! flagged segment that holds no data record: an unflagged segment, and, if the
//! flagged one is entirely empty, anything but a compaction. Either would have
//! been written before the salvage and pass for the caller's own record, so it
//! is damage.

use alloc::vec::Vec;

use crate::format::{self, Header, HeaderRead, HEADER_LEN};
use crate::format::{KIND_DATA, KIND_MARK, KIND_SNAP_END, KIND_SNAP_PART};
use crate::log::LogError;
use crate::medium::LogMedium;
use crate::segment::{Found, Reader};

#[derive(Clone, Copy)]
pub(crate) struct Segment {
    pub index: u16,
    pub header: Header,
    /// Offset just past the last valid record.
    pub end: u32,
    /// Holds a record the caller appended (kind `DATA`).
    pub has_data: bool,
    /// Holds anything other than mark records.
    pub has_records: bool,
}

#[derive(Default)]
pub(crate) struct Analysis {
    /// The log, oldest first.
    pub kept: Vec<Segment>,
    /// Segments to erase, in this order.
    pub erase: Vec<u16>,
    /// Something was half written: a last record or a segment header.
    pub torn: bool,
    /// The kept log still shows a discarded write that no later record has
    /// followed, so the warning must be repeated (see [`discard_on_show`]).
    pub unanswered_discard: bool,
    pub abandoned_snapshot: bool,
    pub discarded_bytes: u64,
    pub last_lsn: u64,
    /// The part of `last_lsn` that the kept segments themselves remember: it
    /// leaves out an abandoned snapshot, which is about to be erased.
    pub kept_lsn: u64,
    /// The last kept segment has damage, not just a torn tail.
    pub last_damaged: bool,
    /// The log was salvaged and the caller has appended nothing since.
    pub salvaged: bool,
    /// Lenient mode only: something was cut off because it was damaged.
    pub damaged: bool,
    /// Lenient mode only: more than one segment looks like an interrupted
    /// creation, which no crash of a writer leaves.
    pub surplus_headers: bool,
    /// Segments that hold nothing but part of a header.
    pub unfinished: Vec<u16>,
    /// Lenient mode only: the kept log ends inside a snapshot that has no
    /// older state behind it, so it must be closed to be kept.
    pub close_snapshot: bool,
}

/// What one segment's records looked like.
struct Walk {
    end: u32,
    /// Offset of damage, if any.
    damage: Option<u32>,
    has_data: bool,
    has_records: bool,
    /// Bytes of an interrupted last write.
    torn_bytes: u32,
}

/// Records must be in LSN order, and snapshot records only inside a snapshot.
struct Order {
    last_lsn: u64,
    in_snapshot: bool,
}

impl Order {
    fn accept(&mut self, lsn: u64, kind: u8) -> bool {
        // A mark may stand anywhere.
        let ok =
            lsn > self.last_lsn && (kind == KIND_MARK || (kind != KIND_DATA) == self.in_snapshot);
        if ok {
            self.last_lsn = lsn;
            if kind == KIND_SNAP_END {
                self.in_snapshot = false;
            }
        }
        ok
    }
}

/// `limit` is what the following segment says about where this one ended;
/// `None` for the newest.
fn walk<M: LogMedium>(
    reader: &mut Reader<'_, M>,
    segment: &Segment,
    limit: Option<u32>,
    order: &mut Order,
) -> Result<Walk, LogError<M::Error>> {
    let (seg, generation) = (segment.index, segment.header.generation);
    let mut at = reader.layout.first;
    let mut walk = Walk {
        end: at,
        damage: None,
        has_data: false,
        has_records: false,
        torn_bytes: 0,
    };
    loop {
        walk.end = at;
        if limit == Some(at) {
            return Ok(walk);
        }
        match reader.record(seg, generation, at)? {
            Found::Record { head, size } => {
                // A record must not straddle the recorded end.
                let fits = limit.is_none_or(|l| at.saturating_add(size) <= l);
                if !fits || !order.accept(head.lsn, head.kind) {
                    walk.damage = Some(at);
                    return Ok(walk);
                }
                walk.has_data |= head.kind == KIND_DATA;
                walk.has_records |= head.kind != KIND_MARK;
                at += size;
            }
            found => {
                if limit.is_some() {
                    // Shorter than the next segment says it was.
                    walk.damage = Some(at);
                    return Ok(walk);
                }
                let Some(used_end) = reader.used_end(seg, at)? else {
                    return Ok(walk);
                };
                let size = match found {
                    Found::Bad { size } => size,
                    _ => None,
                };
                if reader.policy.damage_is_corrupt
                    && reader.newer_record_after(
                        seg,
                        generation,
                        at,
                        size,
                        used_end,
                        order.last_lsn,
                    )?
                {
                    if reader.policy.stop_at_bad_record {
                        walk.damage = Some(at);
                        return Ok(walk);
                    }
                    // Test-only mutant: step over the damage and carry on.
                    at += size.unwrap_or(u32::from(reader.layout.geometry.write_unit));
                    continue;
                }
                walk.torn_bytes = used_end - at;
                return Ok(walk);
            }
        }
    }
}

/// Does the valid run of records in this segment include `SNAP_END`?
fn has_snapshot_end<M: LogMedium>(
    reader: &mut Reader<'_, M>,
    segment: &Segment,
) -> Result<bool, LogError<M::Error>> {
    let mut at = reader.layout.first;
    while let Found::Record { head, size } =
        reader.record(segment.index, segment.header.generation, at)?
    {
        if head.kind == KIND_SNAP_END {
            return Ok(true);
        }
        at += size;
    }
    Ok(false)
}

/// Does the kept log still hold the bytes of a discarded write, with no
/// record after them?
///
/// A user that guards an irreversible effect answers [`Tail::Torn`] by
/// appending a hold. Until that record is durable the warning must survive any
/// further crash, so it is derived from the medium, not remembered:
///
/// ```text
///   [ hdr r r ~~junk ] [ hdr          ]     header written, crash before the
///          seg N         seg N+1            record: N+1 is empty, N still
///                                           shows the discard  -> Torn
///   [ hdr r r ~~junk ] [ hdr hold     ]     the hold is durable  -> Clean
/// ```
///
/// Walk back from the newest segment while segments hold no record (a mark is
/// not one: the caller did not write it).
///
/// [`Tail::Torn`]: crate::Tail::Torn
fn discard_on_show<M: LogMedium>(
    reader: &mut Reader<'_, M>,
    kept: &[Segment],
) -> Result<bool, LogError<M::Error>> {
    for segment in kept.iter().rev() {
        if reader.used_end(segment.index, segment.end)?.is_some() {
            return Ok(true);
        }
        if segment.has_records {
            break;
        }
    }
    Ok(false)
}

/// May this segment serve as a salvage mark: flagged, with no data record, and
/// with no good record beyond what was accepted of it?
pub(crate) fn reusable_mark<M: LogMedium>(
    reader: &mut Reader<'_, M>,
    segment: &Segment,
) -> Result<bool, LogError<M::Error>> {
    if !segment.header.is_salvaged() || segment.has_data {
        return Ok(false);
    }
    let Some(used) = reader.used_end(segment.index, segment.end)? else {
        return Ok(true);
    };
    let generation = segment.header.generation;
    Ok(!reader.newer_record_after(segment.index, generation, segment.end, None, used, 0)?)
}

/// Is this the marker of a salvage with no valid prefix: flagged, linked to
/// nothing, holding at most its mark record, whole or torn? The number is the
/// highest it remembers.
fn bare_marker<M: LogMedium>(
    reader: &mut Reader<'_, M>,
    segment: &Segment,
) -> Result<Option<(Segment, u64)>, LogError<M::Error>> {
    let header = segment.header;
    if !header.is_salvaged() || header.is_snapshot() || header.prev_generation != 0 {
        return Ok(None);
    }
    let mut marker = *segment;
    let mut numbered = header.lsn_floor;
    let first = reader.layout.first;
    if let Found::Record { head, size } = reader.record(segment.index, header.generation, first)? {
        if head.kind != KIND_MARK {
            return Ok(None);
        }
        marker.end = first + size;
        numbered = numbered.max(head.lsn);
    }
    Ok(reusable_mark(reader, &marker)?.then_some((marker, numbered)))
}

/// The highest sequence number readable anywhere on the medium, including in
/// what is about to be dropped.
pub(crate) fn newest_lsn<M: LogMedium>(
    reader: &mut Reader<'_, M>,
) -> Result<u64, LogError<M::Error>> {
    let unit = u32::from(reader.layout.geometry.write_unit);
    let mut newest = 0;
    for segment in survey(reader)?.segments {
        let (index, generation) = (segment.index, segment.header.generation);
        newest = newest.max(segment.header.lsn_floor);
        let used = reader.used_end(index, reader.layout.first)?.unwrap_or(0);
        let mut at = reader.layout.first;
        while at < used {
            let step = match reader.record(index, generation, at)? {
                Found::Record { head, size } => {
                    newest = newest.max(head.lsn);
                    size
                }
                Found::Bad { size } => size.unwrap_or(unit),
                Found::Blank => unit,
            };
            at = at.saturating_add(step);
        }
    }
    Ok(newest)
}

/// A segment of an unfinished snapshot that may be erased before the mark is
/// written: the newest segment, among those to be erased, holding nothing but
/// snapshot parts, without which `open` still refuses the medium and every
/// number it remembers is still remembered elsewhere. Every other condition
/// answers `None`.
pub(crate) fn unfinished_snapshot<M: LogMedium>(
    reader: &mut Reader<'_, M>,
    erase: &[u16],
) -> Result<Option<u16>, LogError<M::Error>> {
    let Some(newest) = survey(reader)?.segments.pop() else {
        return Ok(None);
    };
    let (index, header) = (newest.index, newest.header);
    if !header.is_snapshot() || !erase.contains(&index) {
        return Ok(None);
    }
    let mut at = reader.layout.first;
    while let Found::Record { head, size } = reader.record(index, header.generation, at)? {
        if head.kind != KIND_SNAP_PART {
            return Ok(None);
        }
        at += size;
    }
    // Anything past the parts must be no more than a torn last write.
    let used = reader.used_end(index, at)?;
    if let Some(used) = used {
        if reader.newer_record_after(index, header.generation, at, None, used, 0)? {
            return Ok(None);
        }
    }
    reader.hidden = Some(index);
    let refused = matches!(
        analyze(reader, false),
        Err(LogError::Corrupt { .. } | LogError::Unformatted)
    );
    let remembered = newest_lsn(reader);
    reader.hidden = None;
    Ok((refused && remembered? >= header.lsn_floor).then_some(index))
}

/// Segments sorted into those with a good header and the rest.
struct Survey {
    /// Good headers, oldest generation first.
    segments: Vec<Segment>,
    /// Could be the interrupted creation of a segment.
    unfinished: Vec<(u16, u32)>,
    /// Not erased and not explicable.
    foreign: Vec<(u16, u32)>,
}

fn survey<M: LogMedium>(reader: &mut Reader<'_, M>) -> Result<Survey, LogError<M::Error>> {
    let mut survey = Survey {
        segments: Vec::new(),
        unfinished: Vec::new(),
        foreign: Vec::new(),
    };
    let first = reader.layout.first;
    for index in 0..reader.layout.geometry.segments {
        let mut bytes = [0u8; HEADER_LEN];
        reader.read(index, 0, &mut bytes)?;
        match format::decode_header(&bytes) {
            HeaderRead::Valid(header) => survey.segments.push(Segment {
                index,
                header,
                end: first,
                has_data: false,
                has_records: false,
            }),
            HeaderRead::Version(v) => return Err(LogError::VersionUnsupported(v)),
            HeaderRead::Invalid => {
                let Some(used) = reader.used_end(index, 0)? else {
                    continue;
                };
                // Records are written only after the header is synced, so an
                // unfinished segment holds nothing past its header.
                let erased = reader.layout.geometry.erased;
                if used <= first && format::could_be_torn_header(&bytes, erased) {
                    survey.unfinished.push((index, used));
                } else {
                    survey.foreign.push((index, used));
                }
            }
        }
    }
    // Two segments share a generation only if a salvage was interrupted; its
    // flagged header then comes first, so that a second salvage keeps it.
    survey
        .segments
        .sort_by_key(|s| (s.header.generation, !s.header.is_salvaged()));
    Ok(survey)
}

/// The index in `segments` where the log begins, found through the newest
/// complete snapshot.
fn snapshot_base<M: LogMedium>(
    reader: &mut Reader<'_, M>,
    segments: &[Segment],
    lenient: bool,
) -> Result<Option<usize>, LogError<M::Error>> {
    for i in (0..segments.len()).rev() {
        if !segments[i].header.is_snapshot() || !has_snapshot_end(reader, &segments[i])? {
            continue;
        }
        let mut j = i;
        while !segments[j].header.is_first()
            && j > 0
            && segments[j - 1].header.generation + 1 == segments[j].header.generation
            && segments[j - 1].header.is_snapshot()
        {
            j -= 1;
        }
        if segments[j].header.is_first() {
            return Ok(Some(j));
        }
        if !lenient {
            return Err(corrupt(segments[i].index, 0));
        }
    }
    Ok(None)
}

fn corrupt<E>(segment: u16, offset: u32) -> LogError<E> {
    LogError::Corrupt { segment, offset }
}

/// Reads the whole medium. With `lenient` set, damage truncates the log
/// instead of failing.
pub(crate) fn analyze<M: LogMedium>(
    reader: &mut Reader<'_, M>,
    lenient: bool,
) -> Result<Analysis, LogError<M::Error>> {
    let Survey {
        segments,
        unfinished,
        foreign,
    } = survey(reader)?;
    let mut out = Analysis::default();

    // Only one segment can be being created at a time.
    let extra = foreign.first().or_else(|| unfinished.get(1));
    if let Some(&(index, _)) = extra {
        if segments.is_empty() {
            return Err(LogError::Unformatted);
        }
        if !lenient {
            return Err(corrupt(index, 0));
        }
        if foreign.is_empty() {
            out.surplus_headers = true;
        } else {
            out.damaged = true;
        }
    }
    out.unfinished = unfinished.iter().map(|&(index, _)| index).collect();
    for &(index, used) in unfinished.iter().chain(foreign.iter()) {
        out.erase.push(index);
        out.discarded_bytes += u64::from(used);
        out.torn = true;
    }
    if segments.is_empty() {
        return Ok(out);
    }
    for pair in segments.windows(2) {
        if pair[0].header.generation == pair[1].header.generation && !lenient {
            return Err(corrupt(pair[1].index, 0));
        }
    }

    let found = snapshot_base(reader, &segments, lenient)?;
    let base = found.unwrap_or(0);
    let oldest = segments[base].header;
    let mut stop_before = segments.len();
    if found.is_none() && oldest.prev_generation != 0 {
        // Something older should exist and does not.
        if !lenient {
            return Err(corrupt(segments[base].index, 0));
        }
        out.damaged = true;
        if !oldest.is_first() {
            stop_before = base; // no valid prefix at all
        }
    }

    let mut order = Order {
        last_lsn: 0,
        in_snapshot: false,
    };
    let mut snapshot_start = 0;
    for i in base..stop_before {
        let mut segment = segments[i];
        let header = segment.header;
        let previous = out.kept.last().map(|s| s.header.generation);
        let linked = previous.is_none_or(|g| {
            g.checked_add(1) == Some(header.generation) && header.prev_generation == g
        });
        let in_place = if header.is_first() {
            !order.in_snapshot
        } else {
            header.is_snapshot() == order.in_snapshot
        };
        // What may follow a flagged segment with no data record (see above).
        let follows_marker = match out.kept.last() {
            Some(s) if s.header.is_salvaged() && !s.has_data => {
                header.is_salvaged()
                    && (s.end > reader.layout.first
                        || header.is_first()
                        || reader.used_end(s.index, s.end)?.is_some())
            }
            _ => true,
        };
        if !linked || !in_place || !follows_marker {
            if !lenient {
                return Err(corrupt(segment.index, 0));
            }
            out.damaged = true;
            break;
        }
        if header.is_first() {
            out.kept_lsn = order.last_lsn;
            order.in_snapshot = true;
            snapshot_start = out.kept.len();
        }
        // Every record here is numbered above what had been issued before it.
        order.last_lsn = order.last_lsn.max(header.lsn_floor);
        let limit = segments
            .get(i + 1)
            .filter(|next| header.generation.checked_add(1) == Some(next.header.generation))
            .map(|next| next.header.prev_valid_end);
        let walked = walk(reader, &segment, limit, &mut order)?;
        segment.end = walked.end;
        segment.has_data = walked.has_data;
        segment.has_records = walked.has_records;
        out.last_damaged = walked.damage.is_some();
        out.kept.push(segment);
        if walked.torn_bytes > 0 {
            out.torn = true;
            out.discarded_bytes += u64::from(walked.torn_bytes);
        }
        if let Some(offset) = walked.damage {
            if !lenient {
                return Err(corrupt(segment.index, offset));
            }
            out.damaged = true;
            break;
        }
    }
    out.last_lsn = order.last_lsn;
    if !order.in_snapshot {
        out.kept_lsn = order.last_lsn;
    }

    if order.in_snapshot && !out.kept.is_empty() {
        if snapshot_start > 0 || oldest.prev_generation == 0 {
            // An interrupted compaction: the old state is still all there.
            out.abandoned_snapshot = true;
            for s in &out.kept[snapshot_start..] {
                out.discarded_bytes += u64::from(s.end);
            }
            out.kept.truncate(snapshot_start);
            out.last_damaged = false;
        } else {
            out.kept_lsn = order.last_lsn;
            out.close_snapshot = true;
        }
    }

    // Salvage: a damaged last segment with no good record is a husk. Drop it,
    // so that the mark takes its place and the salvage costs no segment.
    if lenient && out.last_damaged {
        if let Some(&last) = out.kept.last() {
            if last.end == reader.layout.first && !reusable_mark(reader, &last)? {
                out.kept.pop();
                out.last_damaged = false;
                out.close_snapshot &= !out.kept.is_empty();
            }
        }
    }

    // A salvage that found no valid prefix left a marker beside the old
    // segments. Keep it, so that trying again needs no further room.
    if lenient && out.kept.is_empty() {
        for s in &segments {
            if let Some((marker, numbered)) = bare_marker(reader, s)? {
                out.last_lsn = out.last_lsn.max(numbered);
                out.kept_lsn = out.kept_lsn.max(numbered);
                out.kept.push(marker);
                out.last_damaged = false;
                break;
            }
        }
    }

    for s in &out.kept {
        out.salvaged |= s.header.is_salvaged();
        out.salvaged &= !s.has_data;
    }
    out.unanswered_discard = discard_on_show(reader, &out.kept)?;

    // Newest first: first whatever follows the log, then whatever precedes it.
    for i in (0..segments.len()).rev() {
        let index = segments[i].index;
        if !out.kept.iter().any(|s| s.index == index) {
            out.erase.push(index);
        }
    }
    Ok(out)
}
