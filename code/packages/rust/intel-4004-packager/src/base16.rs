//! # Base16: bytes as pairs of hex digits
//!
//! An Intel HEX record is ordinary bytes written as text, two characters per
//! byte.  Each character is one *nibble* (four bits), high nibble first:
//!
//! ```text
//!   byte 0xD5 = 1101 0101
//!                ^^^^ ^^^^
//!                 'D'  '5'     ->  "D5"
//! ```
//!
//! | character | value     |
//! |-----------|-----------|
//! | `0`..`9`  | 0..9      |
//! | `A`..`F`  | 10..15    |
//! | `a`..`f`  | 10..15    |
//!
//! Writing always uses upper case, as Intel HEX files do.  Reading accepts
//! either case.
//!
//! The text being decoded comes from a file, so it is untrusted: every way it
//! can be wrong is an error value, and nothing here can panic.

/// The sixteen digits, indexed by nibble value.
const DIGITS: &[u8; 16] = b"0123456789ABCDEF";

/// Why a string is not base16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DecodeError {
    /// The text has an odd number of bytes, so the last byte is half written.
    OddLength,
    /// Something other than `0`-`9`, `a`-`f` or `A`-`F` appeared.
    InvalidDigit,
}

/// Write `bytes` as upper-case hex, two characters each.
pub(crate) fn encode_upper(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        // Both indexes are below 16: a `u8` shifted right by 4, or masked.
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 0x0F)]));
    }
    text
}

/// Read a hex string back into bytes.
///
/// It works on the UTF-8 *bytes* of `text`, never on string slices, so a
/// multi-byte character cannot land a cut in the middle of itself: each of
/// its bytes is simply not a hex digit.
pub(crate) fn decode(text: &str) -> Result<Vec<u8>, DecodeError> {
    let digits = text.as_bytes();
    // Split into pairs; a digit left over means the length was odd.
    let (pairs, leftover) = digits.as_chunks::<2>();
    if !leftover.is_empty() {
        return Err(DecodeError::OddLength);
    }
    pairs
        .iter()
        .map(|&[high, low]| Ok((nibble(high)? << 4) | nibble(low)?))
        .collect()
}

/// The value of one hex digit.
///
/// Spelled out rather than using `u8::from_str_radix`, which also accepts a
/// leading `+` and would let `"+F"` through as a byte.
fn nibble(digit: u8) -> Result<u8, DecodeError> {
    match digit {
        b'0'..=b'9' => Ok(digit - b'0'),
        b'a'..=b'f' => Ok(digit - b'a' + 10),
        b'A'..=b'F' => Ok(digit - b'A' + 10),
        _ => Err(DecodeError::InvalidDigit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_upper_case_high_nibble_first() {
        assert_eq!(encode_upper(&[]), "");
        assert_eq!(encode_upper(&[0x00, 0x0F, 0xD5, 0xFF]), "000FD5FF");
    }

    #[test]
    fn every_byte_round_trips_in_either_case() {
        let all: Vec<u8> = (0..=u8::MAX).collect();
        let text = encode_upper(&all);
        assert_eq!(text.len(), 512);
        assert_eq!(decode(&text), Ok(all.clone()));
        assert_eq!(decode(&text.to_ascii_lowercase()), Ok(all));
        assert_eq!(decode("aBcD"), Ok(vec![0xAB, 0xCD]));
        assert_eq!(decode(""), Ok(vec![]));
    }

    #[test]
    fn refuses_odd_length() {
        for text in ["0", "ABC", "é0"] {
            assert_eq!(decode(text), Err(DecodeError::OddLength), "{text:?}");
        }
    }

    #[test]
    fn refuses_non_digits() {
        // The neighbours of each digit range, signs, spaces and non-ASCII
        // (two bytes, so the length is even), in both positions.
        for bad in ["/", ":", "@", "G", "`", "g", "+", "-", " ", "\0"] {
            for text in [format!("{bad}0"), format!("0{bad}")] {
                assert_eq!(decode(&text), Err(DecodeError::InvalidDigit), "{text:?}");
            }
        }
        assert_eq!(decode("é"), Err(DecodeError::InvalidDigit));
        assert_eq!(decode("😀"), Err(DecodeError::InvalidDigit));
    }
}
