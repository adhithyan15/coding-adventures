//! Just enough zlib (RFC 1950 and RFC 1951) to read a `LitT` chunk.
//!
//! `LitT` is zlib-compressed on OTP 27. The back end writes it with *stored*
//! blocks only (no compression at all), so a stored-block reader is the whole
//! of what "exactly what we emit" needs. A compressed block (Huffman coded) is
//! `Unmodelled`: it never appears in our artifacts, and an inflate that no test
//! of ours exercises would be code we cannot vouch for.
//!
//! ```text
//!   78 01                     zlib header
//!   [ final|00 ] LEN NLEN data...      one or more stored blocks
//!   adler32(data)             4 bytes, big endian
//! ```

use crate::error::{reject, unmodelled, LoadCode, LoadError};
use crate::limits::Budget;

/// The data inside `stream`. Stored blocks only shrink when unwrapped, so the
/// output is never longer than the input.
pub(crate) fn inflate_stored(stream: &[u8], offset: usize, budget: &mut Budget) -> Result<Vec<u8>, LoadError> {
    let bad = |why: &str| reject::<Vec<u8>>(LoadCode::Format, offset, format!("zlib: {why}"));
    let [cmf, flg, rest @ ..] = stream else { return bad("truncated header") };
    if cmf & 0x0f != 8 || cmf >> 4 > 7 || (u16::from(*cmf) * 256 + u16::from(*flg)) % 31 != 0 || flg & 0x20 != 0 {
        return bad("bad header");
    }
    let mut at = rest;
    // Reserved from the bytes really here, not from any claimed size.
    budget.charge_memory(stream.len(), offset)?;
    let mut out = Vec::with_capacity(stream.len());
    loop {
        let [head, l0, l1, n0, n1, data @ ..] = at else { return bad("truncated block") };
        // BFINAL is bit 0, BTYPE bits 1 and 2; the rest is padding.
        if head & 0x06 != 0 {
            return unmodelled("a compressed (not stored) deflate block", offset);
        }
        let len = u16::from_le_bytes([*l0, *l1]);
        if u16::from_le_bytes([*n0, *n1]) != !len || usize::from(len) > data.len() {
            return bad("bad stored block length");
        }
        let (block, tail) = data.split_at(usize::from(len));
        out.extend_from_slice(block);
        at = tail;
        if head & 1 == 1 {
            break;
        }
    }
    if at != adler32(&out).to_be_bytes() {
        return bad("bad checksum or trailing bytes");
    }
    Ok(out)
}

/// Adler-32 (RFC 1950 §8.2).
fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::LoadLimits;

    fn inflate(s: &[u8]) -> Result<Vec<u8>, LoadError> {
        inflate_stored(s, 0, &mut Budget::new(LoadLimits::DEFAULT))
    }

    /// `zlib:compress/1` at level 0 of `"hello world"`, typed out by hand from
    /// RFC 1950 and 1951; `436929629` is `erlang:adler32(<<"hello world">>)`.
    #[test]
    fn a_stored_stream_round_trips_and_damage_is_caught() {
        let mut s = vec![0x78, 0x01, 0x01, 11, 0, 0xf4, 0xff];
        s.extend_from_slice(b"hello world");
        s.extend_from_slice(&436_929_629u32.to_be_bytes());
        assert_eq!(inflate(&s).unwrap(), b"hello world");
        for (at, what) in [(0, "header"), (3, "length"), (8, "checksum")] {
            let mut bad = s.clone();
            bad[at] ^= 1;
            assert!(matches!(inflate(&bad), Err(LoadError::Rejected { .. })), "{what}");
        }
        for cut in 0..s.len() {
            assert!(inflate(&s[..cut]).is_err(), "cut at {cut}");
        }
        s[2] = 0x03; // a fixed-Huffman block
        assert!(matches!(inflate(&s), Err(LoadError::Unmodelled { .. })));
    }
}
