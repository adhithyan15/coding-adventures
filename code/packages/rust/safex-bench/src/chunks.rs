//! Where a backtracker's search may be cut into chunks of start positions,
//! so that a deadline can be checked between them. The PCRE2 binding
//! (`pcre2.rs`, which needs the `pcre2` feature) says why each rule is there;
//! this part is plain Rust, so the BUILD tests check it without PCRE2.
//!
//! ```text
//! Anywhere, from 0:        "aaaa...a|aaaa...a|aa"   cut at character boundaries,
//!                            256 B    256 B         each chunk's last start = cut
//! AfterNewline, from 0:    "....256 B....xx\n|yy"   cut just after the first
//!                                             ^     newline at or past 256 B
//! None:                    one call for the whole text
//! ```

/// Start positions per call, in bytes of text.
pub const CHUNK_BYTES: usize = 256;

/// Might PCRE2 read `pattern` as holding `\G` or a backtracking verb such
/// as `(*COMMIT)`? Either could make a chunked search answer differently, so
/// such a pattern is searched in one call.
///
/// A plain substring test is wrong both ways round in practice: `\(*` (an
/// escaped parenthesis, repeated) is common in phone-number patterns and
/// holds no verb. So this scan skips what PCRE2 reads as literal:
///
/// - an escape: `\` and the character after it (`\G` itself is the one
///   escape that counts);
/// - `\Q ... \E`, quoted text;
/// - a character class `[ ... ]`, where `(*` is two characters, and a `]`
///   just after `[` or `[^` is a literal; inside it, a POSIX `[:name:]`.
///
/// When it cannot tell (an unclosed class or quote), it says yes: one call
/// is always a correct answer, only a slower one.
pub fn names_g_or_verb(pattern: &str) -> bool {
    let b = pattern.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => match b.get(i + 1) {
                Some(b'G') => return true,
                Some(b'Q') => match find(b, i + 2, b"\\E") {
                    Some(end) => i = end + 2,
                    None => return true,
                },
                _ => i += 2,
            },
            b'[' => match class_end(b, i) {
                Some(end) => i = end + 1,
                None => return true,
            },
            b'(' if b.get(i + 1) == Some(&b'*') => return true,
            _ => i += 1,
        }
    }
    false
}

/// The index of the `]` that closes the class opened at `open`.
fn class_end(b: &[u8], open: usize) -> Option<usize> {
    let mut i = open + 1;
    if b.get(i) == Some(&b'^') {
        i += 1;
    }
    // A `]` first in the class is a literal.
    if b.get(i) == Some(&b']') {
        i += 1;
    }
    while i < b.len() {
        match b[i] {
            b']' => return Some(i),
            b'\\' if b.get(i + 1) == Some(&b'Q') => i = find(b, i + 2, b"\\E")? + 2,
            b'\\' => i += 2,
            b'[' if b.get(i + 1) == Some(&b':') => i = find(b, i + 2, b":]")? + 2,
            _ => i += 1,
        }
    }
    None
}

fn find(b: &[u8], from: usize, what: &[u8]) -> Option<usize> {
    b.get(from..)?
        .windows(what.len())
        .position(|w| w == what)
        .map(|at| from + at)
}

/// Where a pattern lets a search be cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cuts {
    /// One call: anchored, or a line-start pattern without LF newlines.
    None,
    /// Just after a `\n`.
    AfterNewline,
    /// At any character boundary.
    Anywhere,
}

impl Cuts {
    /// The last start offset of the chunk that begins at `from`, and where
    /// the next one begins; `None` for the rest of the text.
    pub fn chunk(self, text: &str, from: usize) -> Option<(usize, usize)> {
        let far = from.checked_add(CHUNK_BYTES)?;
        match self {
            Self::None => None,
            _ if far >= text.len() => None,
            Self::AfterNewline => {
                let at = far + text.as_bytes()[far..].iter().position(|&b| b == b'\n')?;
                Some((at, at + 1))
            }
            Self::Anywhere => {
                let last = (far..text.len()).find(|&i| text.is_char_boundary(i))?;
                let width = text[last..].chars().next()?.len_utf8();
                Some((last, last + width))
            }
        }
    }
}
