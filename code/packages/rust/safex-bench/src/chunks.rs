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
