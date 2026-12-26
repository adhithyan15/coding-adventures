//! # What a TOML syntax error says
//!
//! The TOML reader can render its own error, and that text must not be used.
//! Several of its reasons print a key **decoded**:
//!
//! ```text
//!   "\n\nerror: verification failed" = 1
//!   "\n\nerror: verification failed" = 2
//!
//!   duplicate key `
//!                                       <- these two lines were written
//!   error: verification failed`         <- by whoever wrote the manifest
//! ```
//!
//! A dependency's manifest is someone else's, so those would be lines in the
//! user's terminal that look like the program's own. The message is therefore
//! built here from the two plain parts the reader gives, its reason and where
//! it was, and is **one line**:
//!
//! ```text
//!   line 2, column 1: duplicate key `a` in the line `a = 2`
//! ```
//!
//! The reason's own newlines (`invalid table header\nexpected ...`) become
//! `; `. A newline from a decoded key cannot be told from one of those, so it
//! becomes `; ` too: inline, where it forges nothing.

use std::ops::Range;

/// The most of the offending line that is quoted, in characters.
const MAX_QUOTED_LINE_CHARS: usize = 120;

/// The message for a syntax error with reason `reason` at `span` of `source`.
pub(crate) fn describe(source: &str, reason: &str, span: Option<Range<usize>>) -> String {
    let reason = one_line(&reason.trim_end().replace('\n', "; "));
    let Some(span) = span else {
        return reason;
    };
    // The reader's offsets are bytes. One inside a character, or past the
    // end, is moved back to the nearest boundary rather than trusted.
    let mut at = span.start.min(source.len());
    while !source.is_char_boundary(at) {
        at -= 1;
    }
    let before = &source[..at];
    let start = before.rfind('\n').map_or(0, |newline| newline + 1);
    let line = 1 + before.matches('\n').count();
    let column = 1 + source[start..at].chars().count();
    let text = source[start..].split('\n').next().unwrap_or("");
    let text = collapse_spaces(text.strip_suffix('\r').unwrap_or(text));
    format!(
        "line {line}, column {column}: {reason} in the line `{}`",
        crate::escaped(&text, MAX_QUOTED_LINE_CHARS)
    )
}

/// `text` with every run of white space (not a newline or another control) as
/// one space.
fn collapse_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut spaced = false;
    for c in text.chars() {
        // A tab pads like a space does.
        let space = c == '\t' || (c.is_whitespace() && !crate::is_invisible(c));
        if !space {
            out.push(c);
        } else if !spaced {
            out.push(' ');
        }
        spaced = space;
    }
    out
}

/// `text` with its spaces collapsed and everything invisible escaped.
fn one_line(text: &str) -> String {
    let mut out = String::new();
    for c in collapse_spaces(text).chars() {
        if crate::is_invisible(c) {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_and_column_count_from_one_in_characters() {
        let source = "a = 1\né = x\n";
        let at = source.find('x').unwrap();
        assert_eq!(
            describe(source, "bad", Some(at..at + 1)),
            "line 2, column 5: bad in the line `é = x`"
        );
    }

    #[test]
    fn a_span_at_the_end_past_it_or_inside_a_character_is_safe() {
        for start in 0..8 {
            let message = describe("é\né", "bad", Some(start..start));
            assert!(message.starts_with("line "), "{message}");
        }
        assert_eq!(
            describe("", "bad", Some(9..9)),
            "line 1, column 1: bad in the line ``"
        );
        assert_eq!(describe("a", "bad", None), "bad");
    }

    #[test]
    fn the_reason_is_one_line() {
        assert_eq!(
            describe("", "invalid x\nexpected `]`\n", None),
            "invalid x; expected `]`"
        );
        assert_eq!(describe("", "a \t  b\r\u{2028}c", None), "a b\\r\\u{2028}c");
    }
}
