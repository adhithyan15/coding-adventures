//! An encoder written from the format in DQ00, independently of the crate's
//! own, so that tests can build any image (including ones no writer would).

#![allow(dead_code)]

use record_log::{crc32, Geometry, LogLimits, MemoryMedium};

pub const DATA: u8 = 1;
pub const PART: u8 = 2;
pub const END: u8 = 3;
pub const MARK: u8 = 4;
pub const SNAPSHOT: u16 = 1;
pub const FIRST: u16 = 2;
pub const SALVAGED: u16 = 4;

pub const GEOMETRY: Geometry = Geometry {
    segments: 4,
    segment_bytes: 128,
    erased: 0xFF,
    write_unit: 1,
};

pub const LIMITS: LogLimits = LogLimits {
    max_record: 40,
    reserve_segments: 1,
};

pub fn header(flags: u16, generation: u64, prev: u64, prev_valid_end: u32) -> Vec<u8> {
    header_floor(flags, generation, prev, prev_valid_end, 0)
}

/// A header that remembers sequence numbers up to `floor`.
pub fn header_floor(
    flags: u16,
    generation: u64,
    prev: u64,
    prev_valid_end: u32,
    floor: u64,
) -> Vec<u8> {
    let mut b = b"RLG1".to_vec();
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&flags.to_le_bytes());
    b.extend_from_slice(&generation.to_le_bytes());
    b.extend_from_slice(&prev.to_le_bytes());
    b.extend_from_slice(&prev_valid_end.to_le_bytes());
    b.extend_from_slice(&floor.to_le_bytes());
    let crc = crc32(&b);
    b.extend_from_slice(&crc.to_le_bytes());
    b
}

/// A record with good checksums for a segment of `generation`, claiming
/// `length` payload bytes (normally `payload.len()`), with no padding.
pub fn record_claiming(
    generation: u64,
    kind: u8,
    lsn: u64,
    length: u32,
    payload: &[u8],
) -> Vec<u8> {
    let mut b = length.to_le_bytes().to_vec();
    b.extend_from_slice(&[kind, 0, 0, 0]);
    b.extend_from_slice(&lsn.to_le_bytes());
    let mut seeded = generation.to_le_bytes().to_vec();
    seeded.extend_from_slice(&b);
    b.extend_from_slice(&crc32(&seeded).to_le_bytes());
    b.extend_from_slice(payload);
    let crc = crc32(&b);
    b.extend_from_slice(&crc.to_le_bytes());
    b
}

pub fn record(generation: u64, kind: u8, lsn: u64, payload: &[u8]) -> Vec<u8> {
    record_claiming(generation, kind, lsn, payload.len() as u32, payload)
}

/// A medium whose segment `i` starts with `segments[i]`.
pub fn image(geometry: Geometry, segments: &[Vec<u8>]) -> MemoryMedium {
    let mut medium = MemoryMedium::new(geometry);
    for (i, bytes) in segments.iter().enumerate() {
        medium.overwrite(i as u16, 0, bytes);
    }
    medium
}
