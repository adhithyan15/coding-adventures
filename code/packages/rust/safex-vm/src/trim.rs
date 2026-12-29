//! `, trimmed` (SAFEX20 §4.8): a capture's value without its surrounding
//! whitespace.
//!
//! The match is that of the untrimmed pattern. Only the two offsets handed
//! back move inwards, once a search has chosen its result, so every operation
//! that reads a capture (`find`, `find_all`, `replace`) reads the trimmed one,
//! and `the same text as`, which reads while matching, reads the raw one.
//!
//! ```text
//!   raw capture   "  a b \t"
//!   value            "a b"         leading first, then trailing
//!
//!   raw capture   "   "
//!   value            ""            at the raw capture's end, not its start
//! ```
//!
//! Whitespace is the `whitespace` set of §4.4: ASCII U+0009 to U+000D and
//! U+0020. U+00A0 and U+2028 stay. All six are one byte of UTF-8, and a byte
//! of a longer character is never one of them, so the bytes can be read
//! directly and the offsets stay on character boundaries.
//!
//! ## Cost
//!
//! One metered step for each character read, charged before the read: each
//! removed one, and the one at each end that stops the removal. That is at most
//! `N + 1` for a capture of a text of `N` characters.

use crate::error::MatchError;
use crate::vm::Meters;

/// The six characters.
fn is_whitespace(byte: u8) -> bool {
    matches!(byte, b'\t'..=b'\r' | b' ')
}

/// The span of `text[start..end]` with its surrounding whitespace removed.
pub(crate) fn trimmed(
    meters: &mut Meters,
    text: &str,
    mut start: usize,
    mut end: usize,
) -> Result<(usize, usize), MatchError> {
    let bytes = text.as_bytes();
    while start < end {
        meters.charge(1)?;
        if !bytes.get(start).copied().is_some_and(is_whitespace) {
            break;
        }
        start += 1;
    }
    while start < end {
        meters.charge(1)?;
        if !bytes.get(end - 1).copied().is_some_and(is_whitespace) {
            break;
        }
        end -= 1;
    }
    Ok((start, end))
}
