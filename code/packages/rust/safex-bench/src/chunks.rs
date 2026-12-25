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
/// A plain substring test is too broad: `\(*` (an escaped parenthesis,
/// repeated) is common in phone-number patterns and holds no verb, and
/// treating it as one would cost those patterns the deadline. So this scan
/// skips text it can **prove** literal, and fails closed on everything else:
///
/// - an escape: `\` and the character after it. `\G` counts; `\c` takes the
///   character after it too, so it answers yes;
/// - `\Q ... \E`, quoted text;
/// - a character class `[ ... ]`, where `(*` is two characters. A `]` just
///   after `[` or `[^` is a literal; a `\E` or `\Q` there, which PCRE2 skips
///   before the first character, answers yes, as does a POSIX
///   `[:name:]` whose name is not `^` and letters, and `[.` or `[=`;
/// - a group opened by `(?`, only if it is one whose syntax holds no free
///   text: `(?:`, lookarounds, `(?|`, `(?>`, a named group, or flags
///   without `x`. Comments (`(?#`), `x` (whose `#` starts a comment),
///   callouts (`(?C`) and everything else answer yes.
///
/// When it cannot tell (an unclosed class or quote), it says yes: one call
/// is always a correct answer, only a slower one.
pub fn names_g_or_verb(pattern: &str) -> bool {
    let b = pattern.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => match b.get(i + 1) {
                Some(b'G' | b'c') => return true,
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
            b'(' => match b.get(i + 1) {
                Some(b'*') => return true,
                Some(b'?') if !plain_group(&b[i + 2..]) => return true,
                _ => i += 1,
            },
            _ => i += 1,
        }
    }
    false
}

/// Does `rest`, the text after `(?`, open a group whose syntax holds no free
/// text? Anything not known to be such answers no.
fn plain_group(rest: &[u8]) -> bool {
    match rest {
        [b':' | b'=' | b'!' | b'|' | b'>', ..] => true,
        [b'<', b'=' | b'!', ..] => true,
        [b'<', c, ..] | [b'P', b'<', c, ..] => c.is_ascii_alphabetic() || *c == b'_',
        _ => {
            // Flags, then `)` or `:`; none of them `x`.
            let flags = rest
                .iter()
                .take_while(|c| c.is_ascii_alphabetic() || matches!(c, b'-' | b'^'))
                .count();
            flags > 0
                && matches!(rest.get(flags), Some(b')' | b':'))
                && !rest[..flags].contains(&b'x')
        }
    }
}

/// The index of the `]` that closes the class opened at `open`, if it can be
/// told for certain.
fn class_end(b: &[u8], open: usize) -> Option<usize> {
    let mut i = open + 1;
    if b.get(i) == Some(&b'^') {
        i += 1;
    }
    match (b.get(i), b.get(i + 1)) {
        // A `]` first in the class is a literal.
        (Some(b']'), _) => i += 1,
        // PCRE2 skips `\E` and `\Q\E` before it takes the first character,
        // which may then be a literal `]`. (It also skips spaces under
        // `(?xx)`, which `plain_group` already refuses.)
        (Some(b'\\'), Some(b'E' | b'Q')) => return None,
        _ => {}
    }
    while i < b.len() {
        match b[i] {
            b']' => return Some(i),
            b'\\' => match b.get(i + 1) {
                Some(b'c' | b'Q' | b'E') => return None,
                _ => i += 2,
            },
            b'[' => match b.get(i + 1) {
                // A POSIX name `[:name:]`, accepted in the one shape PCRE2
                // accepts, `^` and letters: any other
                // text makes PCRE2 read `[` and `:` as literals and lex on
                // (a `\Q` there would start quoting), or fail to compile.
                Some(b':') => {
                    let close = find(b, i + 2, b":]")?;
                    let name = &b[i + 2..close];
                    let name = name.strip_prefix(b"^").unwrap_or(name);
                    if name.is_empty() || !name.iter().all(u8::is_ascii_alphabetic) {
                        return None;
                    }
                    i = close + 2;
                }
                Some(b'.' | b'=') => return None,
                _ => i += 1,
            },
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
