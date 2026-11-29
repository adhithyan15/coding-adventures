//! Strict 4-byte MIDI Variable-Length Quantity (VLQ) codec (DAW03).
//!
//! MIDI SMF encodes delta-times and chunk payload lengths as big-endian 7-bit
//! groups where bit 7 (`0x80`) marks continuation and the final byte has bit 7
//! cleared. A valid SMF VLQ has length `1..=4` bytes and encodes an unsigned
//! 28-bit integer in `[0, 0x0FFF_FFFF]`:
//!
//! ```text
//!   1 byte : 0xxxxxxx                                     (0 ..= 127)
//!   2 bytes: 1xxxxxxx 0xxxxxxx                            (128 ..= 16_383)
//!   3 bytes: 1xxxxxxx 1xxxxxxx 0xxxxxxx                   (16_384 ..= 2_097_151)
//!   4 bytes: 1xxxxxxx 1xxxxxxx 1xxxxxxx 0xxxxxxx          (2_097_152 ..= 268_435_455)
//! ```
//!
//! # Security Guarantees
//! - **CWE-835 (Infinite Loops)**: [`decode_vlq`] uses a fixed `0..4` bounded
//!   iterative loop and immediately returns [`MidiError::VlqTooLong`] if the
//!   fourth byte still has its continuation bit set.
//! - **CWE-125 (Out-of-Bounds Read)**: Truncated streams return
//!   [`MidiError::UnexpectedEof`].
//! - **CWE-190 (Integer Overflow)**: [`encode_vlq`] rejects values above
//!   [`MAX_VLQ_VALUE`] with [`MidiError::VlqOverflow`].

use crate::error::{MidiError, MAX_VLQ_BYTES, MAX_VLQ_VALUE};

/// Result of [`decode_vlq_checked`]: decoded 28-bit value and byte count consumed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VlqDecoded {
    /// Decoded unsigned 28-bit value (`0..=0x0FFF_FFFF`).
    pub value: u32,
    /// Number of input bytes consumed (`1..=4`).
    pub consumed: u8,
}

/// Encode a 28-bit unsigned integer into a canonical 1..=4 byte MIDI VLQ vector.
pub fn encode_vlq(value: u32) -> Result<Vec<u8>, MidiError> {
    let mut out = Vec::with_capacity(MAX_VLQ_BYTES);
    encode_vlq_into(value, &mut out)?;
    Ok(out)
}

/// Append a canonical 1..=4 byte MIDI VLQ encoding of `value` into `out`.
///
/// Returns the number of bytes written (`1..=4`) without mutating `out` on error.
pub fn encode_vlq_into(value: u32, out: &mut Vec<u8>) -> Result<usize, MidiError> {
    if value > MAX_VLQ_VALUE {
        return Err(MidiError::VlqOverflow { value });
    }
    let mut buf = [0u8; MAX_VLQ_BYTES];
    let len = if value < 0x80 {
        buf[0] = value as u8;
        1
    } else if value < 0x4000 {
        buf[0] = ((value >> 7) as u8 & 0x7F) | 0x80;
        buf[1] = (value as u8) & 0x7F;
        2
    } else if value < 0x20_0000 {
        buf[0] = ((value >> 14) as u8 & 0x7F) | 0x80;
        buf[1] = ((value >> 7) as u8 & 0x7F) | 0x80;
        buf[2] = (value as u8) & 0x7F;
        3
    } else {
        buf[0] = ((value >> 21) as u8 & 0x7F) | 0x80;
        buf[1] = ((value >> 14) as u8 & 0x7F) | 0x80;
        buf[2] = ((value >> 7) as u8 & 0x7F) | 0x80;
        buf[3] = (value as u8) & 0x7F;
        4
    };
    out.extend_from_slice(&buf[..len]);
    Ok(len)
}

/// Decode a strict 1..=4 byte MIDI VLQ from the start of `input`.
///
/// Returns `(value, bytes_consumed)`. Rejects empty or truncated inputs with
/// [`MidiError::UnexpectedEof`] and >4-byte continuation sequences with
/// [`MidiError::VlqTooLong`].
pub fn decode_vlq(input: &[u8]) -> Result<(u32, usize), MidiError> {
    let mut value: u32 = 0;
    for (idx, &byte) in input.iter().take(MAX_VLQ_BYTES).enumerate() {
        value = (value << 7) | u32::from(byte & 0x7F);
        if (byte & 0x80) == 0 {
            return Ok((value, idx + 1));
        }
        if idx + 1 == MAX_VLQ_BYTES {
            return Err(MidiError::VlqTooLong);
        }
    }
    Err(MidiError::UnexpectedEof { context: "VLQ" })
}

/// Decode a strict 1..=4 byte MIDI VLQ into [`VlqDecoded`] (Warrant-bound API).
pub fn decode_vlq_checked(input: &[u8]) -> Result<VlqDecoded, MidiError> {
    let (value, consumed) = decode_vlq(input)?;
    Ok(VlqDecoded {
        value,
        consumed: consumed as u8,
    })
}
