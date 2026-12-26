//! The bytes on the medium. All integers are little-endian.
//!
//! ```text
//! segment header (40 bytes, padded to the write unit)
//!    0  "RLG1"           4  version u16 = 2     6  flags u16 (1 snapshot,
//!                                                  2 first of it, 4 salvaged)
//!    8  generation u64  16  prev_generation u64 (0 = none)
//!   24  prev_valid_end u32                     28  lsn_floor u64
//!   36  crc u32 of bytes 0..36
//!
//! record (padded with zeros to the write unit)
//!    0  length u32       4  kind u8              5  zero [3]
//!    8  lsn u64         16  head_crc u32 of (generation, bytes 0..16)
//!   20  payload         20+length  crc u32 of bytes 0..20 and payload
//!
//! kinds: 1 data, 2 snapshot part, 3 snapshot end, 4 mark (empty)
//! ```
//!
//! The record has two checksums. `head_crc` lets `length` be trusted before
//! the payload is read, and mixes in the segment's generation, so bytes left
//! over from an earlier use of a segment can never pass. The final `crc`
//! covers everything.

use crate::crc::Crc32;

pub(crate) const HEADER_LEN: usize = 40;
pub(crate) const HEAD_LEN: usize = 20;
pub(crate) const TRAILER_LEN: usize = 4;

pub(crate) const MAGIC: [u8; 4] = *b"RLG1";
pub(crate) const VERSION: u16 = 2;

/// The segment holds (part of) a snapshot.
pub(crate) const FLAG_SNAPSHOT: u16 = 1;
/// The segment is the first of its snapshot.
pub(crate) const FLAG_FIRST: u16 = 2;
/// Written while the log was salvaged and the caller had not yet appended.
pub(crate) const FLAG_SALVAGED: u16 = 4;

/// An ordinary appended record.
pub(crate) const KIND_DATA: u8 = 1;
/// One record of a snapshot.
pub(crate) const KIND_SNAP_PART: u8 = 2;
/// "The snapshot is complete." Its payload is empty.
pub(crate) const KIND_SNAP_END: u8 = 3;
/// An empty record that is nobody's data. It does two jobs:
///
/// * it follows a `SALVAGED` header, so that a damaged header always has bytes
///   past it and can never pass for an interrupted segment creation;
/// * its sequence number remembers numbers whose records have been dropped, so
///   that none is issued twice.
pub(crate) const KIND_MARK: u8 = 4;

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

pub(crate) fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from(u32_at(b, at)) | (u64::from(u32_at(b, at + 4)) << 32)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Header {
    pub flags: u16,
    pub generation: u64,
    pub prev_generation: u64,
    pub prev_valid_end: u32,
    /// The highest sequence number issued when the header was written. It
    /// outlives the records, so no number is handed out twice.
    pub lsn_floor: u64,
}

impl Header {
    pub(crate) fn is_snapshot(&self) -> bool {
        self.flags & FLAG_SNAPSHOT != 0
    }

    pub(crate) fn is_first(&self) -> bool {
        self.flags & FLAG_FIRST != 0
    }

    pub(crate) fn is_salvaged(&self) -> bool {
        self.flags & FLAG_SALVAGED != 0
    }

    /// Fields that no writer of this format produces together.
    fn is_sane(&self) -> bool {
        self.generation != 0
            && (self.prev_generation == 0 || self.prev_generation == self.generation - 1)
            && self.flags & !(FLAG_SNAPSHOT | FLAG_FIRST | FLAG_SALVAGED) == 0
            && (!self.is_first() || self.is_snapshot())
    }

    pub(crate) fn encode(&self) -> [u8; HEADER_LEN] {
        let mut b = [0u8; HEADER_LEN];
        b[0..4].copy_from_slice(&MAGIC);
        b[4..6].copy_from_slice(&VERSION.to_le_bytes());
        b[6..8].copy_from_slice(&self.flags.to_le_bytes());
        b[8..16].copy_from_slice(&self.generation.to_le_bytes());
        b[16..24].copy_from_slice(&self.prev_generation.to_le_bytes());
        b[24..28].copy_from_slice(&self.prev_valid_end.to_le_bytes());
        b[28..36].copy_from_slice(&self.lsn_floor.to_le_bytes());
        let crc = Crc32::new().update(&b[..36]).finish();
        b[36..40].copy_from_slice(&crc.to_le_bytes());
        b
    }
}

pub(crate) enum HeaderRead {
    Valid(Header),
    Invalid,
    /// Intact, but written by a format this code does not know.
    Version(u16),
}

pub(crate) fn decode_header(b: &[u8; HEADER_LEN]) -> HeaderRead {
    // Version 1 had a shorter header, so its checksum is elsewhere. Name it
    // rather than call it foreign.
    if b[0..4] == MAGIC
        && u16_at(b, 4) == 1
        && Crc32::new().update(&b[..28]).finish() == u32_at(b, 28)
    {
        return HeaderRead::Version(1);
    }
    if b[0..4] != MAGIC || Crc32::new().update(&b[..36]).finish() != u32_at(b, 36) {
        return HeaderRead::Invalid;
    }
    let version = u16_at(b, 4);
    if version != VERSION {
        return HeaderRead::Version(version);
    }
    let header = Header {
        flags: u16_at(b, 6),
        generation: u64_at(b, 8),
        prev_generation: u64_at(b, 16),
        prev_valid_end: u32_at(b, 24),
        lsn_floor: u64_at(b, 28),
    };
    if header.is_sane() {
        HeaderRead::Valid(header)
    } else {
        HeaderRead::Invalid
    }
}

/// Could `b` be a header that was only partly written? Each byte must then be
/// either still erased or the byte that was being written; the fixed bytes are
/// the ones that can be checked.
pub(crate) fn could_be_torn_header(b: &[u8; HEADER_LEN], erased: u8) -> bool {
    let version = VERSION.to_le_bytes();
    MAGIC
        .iter()
        .chain(version.iter())
        .zip(b.iter())
        .all(|(&expected, &found)| found == expected || found == erased)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Head {
    pub length: u32,
    pub kind: u8,
    pub lsn: u64,
}

fn head_crc(generation: u64, first16: &[u8]) -> u32 {
    Crc32::new()
        .update(&generation.to_le_bytes())
        .update(first16)
        .finish()
}

pub(crate) fn encode_head(generation: u64, head: Head) -> [u8; HEAD_LEN] {
    let mut b = [0u8; HEAD_LEN];
    b[0..4].copy_from_slice(&head.length.to_le_bytes());
    b[4] = head.kind;
    b[8..16].copy_from_slice(&head.lsn.to_le_bytes());
    let crc = head_crc(generation, &b[..16]);
    b[16..20].copy_from_slice(&crc.to_le_bytes());
    b
}

/// The head, if its checksum holds and its fields are ones a writer produces.
pub(crate) fn decode_head(generation: u64, b: &[u8; HEAD_LEN]) -> Option<Head> {
    if head_crc(generation, &b[..16]) != u32_at(b, 16) || b[5..8] != [0, 0, 0] {
        return None;
    }
    let head = Head {
        length: u32_at(b, 0),
        kind: b[4],
        lsn: u64_at(b, 8),
    };
    let known = matches!(head.kind, KIND_DATA | KIND_SNAP_PART)
        || (matches!(head.kind, KIND_SNAP_END | KIND_MARK) && head.length == 0);
    known.then_some(head)
}

/// Headers and heads whose checksum holds but which no writer produces.
#[cfg(test)]
mod hostile_format_tests {
    use super::*;

    #[test]
    fn a_checksummed_but_impossible_header_is_invalid() {
        let sane = Header {
            flags: 0,
            generation: 5,
            prev_generation: 4,
            prev_valid_end: 0,
            lsn_floor: 0,
        };
        let valid = |h: Header| matches!(decode_header(&h.encode()), HeaderRead::Valid(_));
        assert!(valid(sane));
        assert!(valid(Header {
            prev_generation: 0,
            ..sane
        }));
        for insane in [
            Header {
                generation: 0,
                prev_generation: 0,
                ..sane
            },
            Header {
                prev_generation: 3,
                ..sane
            },
            Header {
                flags: 0x8000,
                ..sane
            },
            // First of a snapshot, but not part of one.
            Header {
                flags: FLAG_FIRST,
                ..sane
            },
        ] {
            assert!(!valid(insane));
        }
    }

    #[test]
    fn a_checksummed_but_impossible_record_head_is_refused() {
        let head = |kind, length| Head {
            length,
            kind,
            lsn: 1,
        };
        let decoded = |h| decode_head(1, &encode_head(1, h)).is_some();
        assert!(decoded(head(KIND_DATA, 3)));
        assert!(decoded(head(KIND_SNAP_END, 0)));
        assert!(!decoded(head(KIND_SNAP_END, 3)));
        assert!(!decoded(head(0xFF, 0)));
        // Reserved bytes set, with the checksum recomputed over them.
        let mut bytes = encode_head(1, head(KIND_DATA, 3));
        bytes[5] = 1;
        let crc = head_crc(1, &bytes[..16]);
        bytes[16..20].copy_from_slice(&crc.to_le_bytes());
        assert!(decode_head(1, &bytes).is_none());
    }
}
