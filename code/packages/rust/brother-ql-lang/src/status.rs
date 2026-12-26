//! The printer's 32-byte status reply.
//!
//! Only the length and the first three bytes are required: firmware differs
//! from the reference in "reserved" bytes, and a parser that insisted on them
//! would refuse a real printer (it happened, see PRN04).

use command_stream::record::{uint_at, Check, Endian, Field, Len, Record, Value};
use command_stream::Error;

use crate::flaw::{Flaw, Flaws};

pub const STATUS_BYTES: usize = 32;

pub const STATUS: Record = Record {
    name: "ql-status",
    fields: &[
        Field::u8("mark", Check::Range(0x80, 0x80)),
        Field::u8("size", Check::Range(0x20, 0x20)),
        Field::u8("brand", Check::Range(0x42, 0x42)),
        Field::u8("series", Check::Any),
        Field::u8(
            "model",
            Check::Named(&[(0x38, "QL-800"), (0x39, "QL-810W"), (0x41, "QL-820NWB")]),
        ),
        Field::bytes("reserved5", Len::Fixed(3)),
        Field::u8("error1", Check::Any),
        Field::u8("error2", Check::Any),
        Field::u8("width_mm", Check::Any),
        Field::u8(
            "media",
            Check::Named(&[
                (0, "none"),
                (0x0A, "continuous"),
                (0x4A, "continuous"),
                (0x0B, "die-cut"),
                (0x4B, "die-cut"),
            ]),
        ),
        Field::bytes("reserved12", Len::Fixed(2)),
        Field::u8("reserved14", Check::Any),
        Field::u8("mode", Check::Any),
        Field::u8("reserved16", Check::Any),
        Field::u8("length_mm", Check::Any),
        Field::u8(
            "status",
            Check::Named(&[
                (0, "reply"),
                (1, "completed"),
                (2, "error"),
                (4, "turned off"),
                (5, "notification"),
                (6, "phase change"),
            ]),
        ),
        Field::u8("phase", Check::Named(&[(0, "receiving"), (1, "printing")])),
        Field::uint("phase_number", 2, Endian::Big, Check::Any),
        Field::u8(
            "notification",
            Check::Named(&[(0, "none"), (3, "cooling started"), (4, "cooling finished")]),
        ),
        Field::bytes("reserved23", Len::Fixed(9)),
    ],
    rules: &[],
};

/// The decoded reply. `raw` keeps every byte, including undecoded ones.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Status {
    pub raw: [u8; STATUS_BYTES],
    pub model: u8,
    /// Error information 1 in the low byte, 2 in the high byte.
    pub errors: u16,
    pub width_mm: u8,
    pub media: u8,
    pub length_mm: u8,
    pub status_type: u8,
    pub phase: u8,
}

/// Parses exactly 32 bytes.
pub fn parse_status(bytes: &[u8]) -> Result<Status, Error> {
    parse_with(bytes, Flaws::default())
}

pub(crate) fn parse_with(bytes: &[u8], flaws: Flaws) -> Result<Status, Error> {
    let values = STATUS.parse_exact(bytes)?;
    let byte = |i| u8::try_from(uint_at(&values, i).unwrap_or(0)).unwrap_or(0);
    let mut raw = [0; STATUS_BYTES];
    // `parse_exact` used all of `bytes` and the layout is 32 long.
    raw.iter_mut().zip(bytes).for_each(|(to, &from)| *to = from);
    let (low, high) = if flaws.has(Flaw::SwapsErrorBytes) {
        (byte(7), byte(6))
    } else {
        (byte(6), byte(7))
    };
    Ok(Status {
        raw,
        model: byte(4),
        errors: u16::from(low) | (u16::from(high) << 8),
        width_mm: byte(8),
        media: byte(9),
        length_mm: byte(14),
        status_type: byte(15),
        phase: byte(16),
    })
}

/// The fields of a reply, for listings and for writing one back.
pub fn values(status: &Status) -> Result<alloc::vec::Vec<Value<'_>>, Error> {
    STATUS.parse_exact(&status.raw)
}

/// Frames a reply stream. Returns how many bytes to drop and a reply if one
/// started at the front. `(0, None)` means wait for more. A bad front costs
/// one byte, so the caller always makes progress.
pub fn frame_status(buffer: &[u8]) -> (usize, Option<Status>) {
    let header = [0x80, 0x20, 0x42];
    let plausible = buffer.iter().zip(header).all(|(&a, b)| a == b);
    if !plausible {
        return (1, None);
    }
    match buffer.get(..STATUS_BYTES).map(parse_status) {
        None => (0, None),
        Some(Ok(status)) => (STATUS_BYTES, Some(status)),
        Some(Err(_)) => (1, None),
    }
}
