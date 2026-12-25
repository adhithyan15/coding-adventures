//! # A nesting limit, checked before the TOML reader recurses
//!
//! A TOML reader recurses once per `[` or `{`. The one in use stops at a
//! depth of 80, but on a 1 MiB thread (and an unoptimised build) its stack
//! runs out first, near 70: the process **aborts**, with no error to catch.
//! A real manifest nests three deep (`handlers = [{ kinds = [..] }]`), so a
//! much lower limit is checked here first, by looking at the text alone.
//!
//! Only brackets that are structure may count: those inside a string or a
//! comment are just characters.
//!
//! ```text
//!   a = "[[[["   # [[[[        depth 0: a string and a comment
//!   a = [{ b = [1] }]          depth 3
//! ```
//!
//! This is not a TOML validator and need not be. On text that is valid up to
//! some point it agrees with the reader up to that point, and the reader
//! stops at the first error, so the reader never goes deeper than was counted
//! here.

use crate::ManifestError;

/// The deepest `[`/`{` nesting a manifest may hold (UI29 §4.2.1).
pub(crate) const MAX_NESTING: usize = 16;

/// Refuse text whose brackets and braces nest past [`MAX_NESTING`].
pub(crate) fn check_nesting(source: &str) -> Result<(), ManifestError> {
    let bytes = source.as_bytes();
    let (mut at, mut depth) = (0, 0usize);
    while at < bytes.len() {
        match bytes[at] {
            b'#' => {
                while at < bytes.len() && bytes[at] != b'\n' {
                    at += 1;
                }
            }
            b'"' | b'\'' => {
                at = end_of_string(bytes, at);
                continue;
            }
            b'[' | b'{' => {
                depth += 1;
                if depth > MAX_NESTING {
                    return Err(ManifestError::TooDeeplyNested { limit: MAX_NESTING });
                }
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        at += 1;
    }
    Ok(())
}

/// The index just past the string that opens at `open`. All four TOML forms:
/// `"basic"` and `'literal'`, each also tripled for several lines. Only the
/// double-quoted forms have backslash escapes.
fn end_of_string(bytes: &[u8], open: usize) -> usize {
    let quote = bytes[open];
    let triple = bytes[open..].starts_with(&[quote; 3]);
    let mut at = open + if triple { 3 } else { 1 };
    while at < bytes.len() {
        if quote == b'"' && bytes[at] == b'\\' {
            at += 2;
        } else if triple && bytes[at..].starts_with(&[quote; 3]) {
            // Up to two more quotes may belong to the string: `""""` closes.
            let mut end = at + 3;
            while end < at + 5 && bytes.get(end) == Some(&quote) {
                end += 1;
            }
            return end;
        } else if !triple && (bytes[at] == quote || bytes[at] == b'\n') {
            return at + 1;
        } else {
            at += 1;
        }
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deep(n: usize) -> String {
        format!("{}{}", "[".repeat(n), "]".repeat(n))
    }

    #[test]
    fn the_limit_is_the_last_depth_accepted() {
        assert!(check_nesting(&deep(MAX_NESTING)).is_ok());
        assert_eq!(
            check_nesting(&deep(MAX_NESTING + 1)),
            Err(ManifestError::TooDeeplyNested { limit: MAX_NESTING })
        );
        assert!(check_nesting(&"{".repeat(MAX_NESTING + 1)).is_err());
        // Siblings do not add up.
        assert!(check_nesting(&deep(3).repeat(100)).is_ok());
        assert!(check_nesting(&"]".repeat(100)).is_ok());
    }

    #[test]
    fn brackets_in_strings_and_comments_do_not_count() {
        let many = "[".repeat(100);
        for text in [
            format!("# {many}"),
            format!("a = \"{many}\""),
            format!("a = \"\\\"{many}\""),
            format!("a = '{many}'"),
            format!("a = \"\"\"\n{many}\n\"\"\""),
            format!("a = '''\n{many}\n'''"),
            format!("a = \"\"\"x\\\"\"\" {many}\"\"\""),
            format!("a = \"unterminated {many}"),
        ] {
            assert!(check_nesting(&text).is_ok(), "{text}");
        }
    }

    /// What follows a string is structure again, however the string ended.
    #[test]
    fn brackets_after_a_string_or_comment_count() {
        let many = "[".repeat(MAX_NESTING + 1);
        for before in [
            "a = \"x\" ",
            "a = \"x\\\\\" ",
            "a = 'x\\' ",
            "a = \"\"\"x\"\"\"\" ",
            "a = \"\"\"x\"\"\"\"\" ",
            "# c\n",
            "a = \"open\n",
        ] {
            assert!(
                check_nesting(&format!("{before}{many}")).is_err(),
                "{before}"
            );
        }
    }
}
