//! Reading one segment: is there a record here, and is the rest empty?

use alloc::vec::Vec;

use crate::crc::Crc32;
use crate::format::{self, Head, HEADER_LEN, HEAD_LEN, TRAILER_LEN};
use crate::log::LogError;
use crate::medium::{Geometry, LogMedium};

/// How much is read at a time when the content itself is not wanted.
const CHUNK: usize = 128;

/// Deliberate faults that tests switch on to show that each property can fail.
/// Production code only ever uses [`Policy::SOUND`], and nothing outside this
/// crate can make another.
#[derive(Clone, Copy)]
pub(crate) struct Policy {
    pub sync_appends: bool,
    pub check_body_crc: bool,
    pub stop_at_bad_record: bool,
    pub damage_is_corrupt: bool,
    pub resume_lsn: bool,
    pub erase_after_snapshot_end: bool,
    pub leave_torn_segment: bool,
    pub poison_on_error: bool,
    pub generation_in_crc: bool,
}

impl Policy {
    pub(crate) const SOUND: Policy = Policy {
        sync_appends: true,
        check_body_crc: true,
        stop_at_bad_record: true,
        damage_is_corrupt: true,
        resume_lsn: true,
        erase_after_snapshot_end: true,
        leave_torn_segment: true,
        poison_on_error: true,
        generation_in_crc: true,
    };

    /// The generation as it enters a record's head checksum.
    pub(crate) fn crc_generation(&self, generation: u64) -> u64 {
        if self.generation_in_crc {
            generation
        } else {
            0
        }
    }
}

/// The derived numbers of a validated geometry.
#[derive(Clone, Copy)]
pub(crate) struct Layout {
    pub geometry: Geometry,
    /// Offset of the first record: the header rounded up to the write unit.
    pub first: u32,
}

impl Layout {
    /// `None` if a record of `max_record` bytes could not fit in a segment.
    pub(crate) fn new(geometry: Geometry, max_record: u32) -> Option<Layout> {
        let unit = u64::from(geometry.write_unit);
        if geometry.segments == 0 || unit == 0 || !matches!(geometry.erased, 0x00 | 0xFF) {
            return None;
        }
        let first = (HEADER_LEN as u64).next_multiple_of(unit);
        let largest =
            (u64::from(max_record) + (HEAD_LEN + TRAILER_LEN) as u64).next_multiple_of(unit);
        // Room for a mark record too, so that any record still fits in a
        // segment that salvage has just marked.
        let mark = ((HEAD_LEN + TRAILER_LEN) as u64).next_multiple_of(unit);
        if first + mark + largest > u64::from(geometry.segment_bytes) {
            return None;
        }
        Some(Layout {
            geometry,
            // At most `segment_bytes`, so it fits.
            first: first as u32,
        })
    }

    /// Bytes a record with `length` payload bytes occupies, or `None` if it
    /// cannot start at `offset` and end inside the segment.
    pub(crate) fn extent(&self, offset: u32, length: u64) -> Option<u32> {
        let unit = u64::from(self.geometry.write_unit);
        let size = length
            .checked_add((HEAD_LEN + TRAILER_LEN) as u64)?
            .checked_next_multiple_of(unit)?;
        let end = u64::from(offset).checked_add(size)?;
        (end <= u64::from(self.geometry.segment_bytes)).then_some(size as u32)
    }
}

/// What is found at one offset.
pub(crate) enum Found {
    /// A whole record with good checksums.
    Record { head: Head, size: u32 },
    /// Erased bytes where a head would be.
    Blank,
    /// Something else. `size` is known if the head itself was good.
    Bad { size: Option<u32> },
}

pub(crate) struct Reader<'a, M: LogMedium> {
    pub medium: &'a mut M,
    pub layout: Layout,
    pub policy: Policy,
    /// A segment to read as if it were erased, to ask what the medium would
    /// say without it.
    pub hidden: Option<u16>,
}

impl<M: LogMedium> Reader<'_, M> {
    pub(crate) fn read(
        &mut self,
        seg: u16,
        offset: u32,
        buf: &mut [u8],
    ) -> Result<(), LogError<M::Error>> {
        if self.hidden == Some(seg) {
            buf.fill(self.layout.geometry.erased);
            return Ok(());
        }
        self.medium.read(seg, offset, buf).map_err(LogError::Medium)
    }

    /// The offset just past the last byte at or after `from` that is not
    /// erased, or `None` if all of them are.
    pub(crate) fn used_end(
        &mut self,
        seg: u16,
        from: u32,
    ) -> Result<Option<u32>, LogError<M::Error>> {
        let erased = self.layout.geometry.erased;
        let end = self.layout.geometry.segment_bytes;
        let mut chunk = [0u8; CHUNK];
        let mut at = from.min(end);
        let mut used = None;
        while at < end {
            let n = (end - at).min(CHUNK as u32);
            let part = &mut chunk[..n as usize];
            self.read(seg, at, part)?;
            if let Some(i) = part.iter().rposition(|&b| b != erased) {
                used = Some(at + i as u32 + 1);
            }
            at += n;
        }
        Ok(used)
    }

    /// Examines the record at `offset` of a segment with this generation.
    /// The payload is checked in small pieces, so a damaged length never
    /// causes a large allocation.
    pub(crate) fn record(
        &mut self,
        seg: u16,
        generation: u64,
        offset: u32,
    ) -> Result<Found, LogError<M::Error>> {
        let end = self.layout.geometry.segment_bytes;
        if offset > end || end - offset < HEAD_LEN as u32 {
            return Ok(Found::Blank);
        }
        let mut bytes = [0u8; HEAD_LEN];
        self.read(seg, offset, &mut bytes)?;
        if bytes.iter().all(|&b| b == self.layout.geometry.erased) {
            return Ok(Found::Blank);
        }
        let generation = self.policy.crc_generation(generation);
        let Some(head) = format::decode_head(generation, &bytes) else {
            return Ok(Found::Bad { size: None });
        };
        let Some(size) = self.layout.extent(offset, u64::from(head.length)) else {
            return Ok(Found::Bad { size: None });
        };
        let mut crc = Crc32::new().update(&bytes);
        let mut chunk = [0u8; CHUNK];
        let mut at = offset + HEAD_LEN as u32;
        let mut left = head.length;
        while left > 0 {
            let n = left.min(CHUNK as u32);
            self.read(seg, at, &mut chunk[..n as usize])?;
            crc = crc.update(&chunk[..n as usize]);
            at += n;
            left -= n;
        }
        let mut stored = [0u8; TRAILER_LEN];
        self.read(seg, at, &mut stored)?;
        if self.policy.check_body_crc && crc.finish() != u32::from_le_bytes(stored) {
            return Ok(Found::Bad { size: Some(size) });
        }
        Ok(Found::Record { head, size })
    }

    /// Reads the payload of a record already found to be good.
    ///
    /// The checksum is verified again over the bytes actually returned: a
    /// medium may answer differently the second time, and a payload that was
    /// not the one checked must never reach the caller.
    pub(crate) fn payload(
        &mut self,
        seg: u16,
        offset: u32,
        length: u32,
        out: &mut Vec<u8>,
    ) -> Result<(), LogError<M::Error>> {
        out.clear();
        out.resize(length as usize, 0);
        let mut head = [0u8; HEAD_LEN];
        self.read(seg, offset, &mut head)?;
        self.read(seg, offset + HEAD_LEN as u32, out)?;
        let mut stored = [0u8; TRAILER_LEN];
        self.read(seg, offset + HEAD_LEN as u32 + length, &mut stored)?;
        let crc = Crc32::new().update(&head).update(out).finish();
        if self.policy.check_body_crc && crc != u32::from_le_bytes(stored) {
            out.clear();
            return Err(LogError::Corrupt {
                segment: seg,
                offset,
            });
        }
        Ok(())
    }

    /// Is there a good record newer than `last_lsn` somewhere after the bad
    /// one at `offset`? If so the bad one was not an interrupted last write.
    ///
    /// A good head's length is trusted and skipped over, which keeps the scan
    /// linear and ignores bytes inside a payload that look like a record.
    pub(crate) fn newer_record_after(
        &mut self,
        seg: u16,
        generation: u64,
        offset: u32,
        size: Option<u32>,
        used_end: u32,
        last_lsn: u64,
    ) -> Result<bool, LogError<M::Error>> {
        let unit = u32::from(self.layout.geometry.write_unit);
        let mut at = offset.saturating_add(size.unwrap_or(unit));
        while at < used_end {
            let step = match self.record(seg, generation, at)? {
                Found::Record { head, .. } if head.lsn > last_lsn => return Ok(true),
                Found::Record { size, .. } => size,
                Found::Bad { size } => size.unwrap_or(unit),
                Found::Blank => unit,
            };
            at = at.saturating_add(step);
        }
        Ok(false)
    }
}
