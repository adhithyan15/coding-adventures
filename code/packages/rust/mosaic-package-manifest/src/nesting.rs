//! # A nesting limit, checked before the TOML reader recurses
//!
//! A TOML reader recurses once for every table or array inside another. The
//! one in use runs out of stack before its own limits stop it, and then the
//! process **aborts**, with no error to catch. So the depth is bounded here
//! first, by looking at the text alone.
//!
//! ## What nests
//!
//! Brackets and braces, and also **the dots of dotted keys**: each is one
//! more table, with no bracket in sight.
//!
//! ```text
//!   x = { a = [1] }        brace, bracket                    depth 2
//!   a.b.c = 1              two dots                          depth 2
//!   [a.b]                  header: one dot (it stays in
//!   c.d = { e.f = 1 }      force below), key dot, brace, dot depth 4
//! ```
//!
//! The reader limits the parts of *one* key (79), but not the sum: 16 braces
//! each opened by a 79-part key is some 1,300 tables. So everything that
//! nests is charged to **one budget**: open brackets and braces, the dots of
//! the keys that opened them, the dots of the current table header, and the
//! dots of the key being written. No key may have more than
//! [`MAX_KEY_PARTS`] parts. These are all the ways TOML can nest.
//!
//! `[[a.b]]` is a header like any other. Its dots are counted the same way;
//! the array levels it can add are at most one per part, so at most
//! [`MAX_KEY_PARTS`] more.
//!
//! ## Where the number comes from
//!
//! Measured with `toml` 0.8.23 on a 1 MiB thread in an unoptimised build, the
//! worst case: it survives 48 nested inline tables (aborts at 49), 70 arrays,
//! and 131 tables made mostly by dotted keys. Optimised builds survive
//! several hundred. The deepest text accepted here is 21 containers below
//! the root: four array-of-tables headers (`[[a]]` to `[[a.b.c.d]]`) give 8
//! levels for a charge of 3, then 13 more of the budget. A security review
//! found the smallest stack that survives the deepest accepted shapes: 370 KiB
//! unoptimised and 86 KiB optimised, so 2.7x headroom on a 1 MiB debug thread.
//! A real manifest nests three deep.
//!
//! Only structure counts: brackets and dots inside a string or a comment are
//! just characters. (`1.5` is charged one dot, which is harmless.)
//!
//! This is not a TOML validator and need not be. On text that is valid up to
//! some point it agrees with the reader up to that point, and the reader
//! stops at the first error, so the reader never goes deeper than was counted
//! here. Still, deciding a recursive reader's depth from outside it is
//! fragile: it rests on knowing everything that reader recurses on. An
//! in-repo reader with its own depth bound (planned: bounded TOML) should
//! replace this module.

use crate::ManifestError;

/// The deepest nesting a manifest may hold (UI29 §4.2.1).
pub(crate) const MAX_NESTING: usize = 16;

/// The most parts a dotted key or table header may have. The schema's
/// deepest (`app.layouts`) has two.
pub(crate) const MAX_KEY_PARTS: usize = 4;

/// What the scan knows at one point in the text.
#[derive(Default)]
struct Scan {
    /// The cost of each open `[` or `{`: one, plus the dots of its key.
    open: Vec<usize>,
    /// The sum of `open`.
    open_cost: usize,
    /// Dots of the table header in force; every key below it is that deep.
    header_dots: usize,
    /// Are we between a header's brackets?
    in_header: bool,
    /// Dots of the key (or header, or number) being read.
    run_dots: usize,
    /// Dots of the key before the last `=`, owed by the value if it opens.
    key_dots: usize,
    /// Has this line or entry had its `=`? A `[` with none, outside every
    /// bracket, starts a header.
    after_equals: bool,
}

impl Scan {
    fn check_budget(&self) -> Result<(), ManifestError> {
        // A header's dots are already in `header_dots`.
        let writing = if self.in_header { 0 } else { self.run_dots };
        if self.open_cost + self.header_dots + writing > MAX_NESTING {
            return Err(ManifestError::TooDeeplyNested { limit: MAX_NESTING });
        }
        Ok(())
    }

    /// A key, header part or value has ended.
    fn end_entry(&mut self) {
        self.run_dots = 0;
        self.key_dots = 0;
        self.after_equals = false;
    }

    fn byte(&mut self, byte: u8) -> Result<(), ManifestError> {
        match byte {
            b'.' => {
                self.run_dots += 1;
                if self.run_dots >= MAX_KEY_PARTS {
                    return Err(ManifestError::DottedKeyTooLong {
                        limit: MAX_KEY_PARTS,
                    });
                }
                if self.in_header {
                    self.header_dots += 1;
                }
                self.check_budget()?;
            }
            b'=' => {
                self.key_dots = self.run_dots;
                self.run_dots = 0;
                self.after_equals = true;
            }
            b'[' | b'{' => {
                if byte == b'[' && self.open.is_empty() && !self.after_equals {
                    self.in_header = true;
                    self.header_dots = 0;
                }
                let cost = 1 + self.key_dots;
                self.open.push(cost);
                self.open_cost += cost;
                self.end_entry();
                self.check_budget()?;
            }
            b']' | b'}' => {
                self.open_cost -= self.open.pop().unwrap_or(0);
                if self.open.is_empty() {
                    self.in_header = false;
                }
                self.end_entry();
            }
            b',' | b'\n' => self.end_entry(),
            _ => {}
        }
        Ok(())
    }
}

/// Refuse text that nests past [`MAX_NESTING`], or writes a key of more than
/// [`MAX_KEY_PARTS`] parts.
pub(crate) fn check_nesting(source: &str) -> Result<(), ManifestError> {
    let bytes = source.as_bytes();
    let mut scan = Scan::default();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'#' => {
                while at < bytes.len() && bytes[at] != b'\n' {
                    at += 1;
                }
            }
            b'"' | b'\'' => at = end_of_string(bytes, at),
            byte => {
                scan.byte(byte)?;
                at += 1;
            }
        }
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

    fn too_deep() -> Result<(), ManifestError> {
        Err(ManifestError::TooDeeplyNested { limit: MAX_NESTING })
    }

    #[test]
    fn a_key_has_at_most_four_parts() {
        let long = Err(ManifestError::DottedKeyTooLong {
            limit: MAX_KEY_PARTS,
        });
        for (ok, over) in [
            ("a.b.c.d = 1", "a.b.c.d.e = 1"),
            ("[a.b.c.d]", "[a.b.c.d.e]"),
            ("[[a.b.c.d]]", "[[a.b.c.d.e]]"),
            ("x = { a.b.c.d = 1 }", "x = { a.b.c.d.e = 1 }"),
            ("\"a\" . b . 'c' . d = 1", "\"a\" . b . 'c' . d . \"e\" = 1"),
        ] {
            assert_eq!(check_nesting(ok), Ok(()), "{ok}");
            assert_eq!(check_nesting(over), long, "{over}");
        }
    }

    /// Dots in values, strings and comments, and on separate lines or
    /// entries, do not add up.
    #[test]
    fn only_dots_that_nest_add_up() {
        for text in [
            "a.b = 1.5\n".repeat(50),
            "[a.b.c.d]\n".repeat(50),
            format!("x = [{}]", "1.5, 1979-05-27T07:32:00.999, ".repeat(50)),
            format!("x = {{ {} z = 1 }}", "a.b = 1.5, ".repeat(50)),
            format!("x = \"{0}\" # {0}", "a.".repeat(50)),
        ] {
            assert_eq!(check_nesting(&text), Ok(()), "{text}");
        }
    }

    /// Header, key and brace dots are charged to one budget.
    #[test]
    fn dots_and_brackets_share_the_budget() {
        // `levels` braces, each opened by a four-part key: 4 each.
        let braces = |levels| format!("x = {}", "{ a.b.c.d = ".repeat(levels));
        // x's brace costs 1, then each further brace 1 + 3.
        assert_eq!(check_nesting(&braces(4)), Ok(()));
        assert_eq!(check_nesting(&braces(5)), too_deep());
        // A header's three dots stay charged to what follows it.
        let under = |n: usize| format!("[h.h.h.h]\nx = {}", "[".repeat(n));
        assert_eq!(check_nesting(&under(13)), Ok(()));
        assert_eq!(check_nesting(&under(14)), too_deep());
        assert_eq!(
            check_nesting("[h.h.h.h]\nx = { a.b.c.d = { a.b.c.d = { a.b.c.d = { a.b"),
            too_deep()
        );
        // The next header replaces them.
        let next = format!("[h.h.h.h]\n[k]\nx = {}", "[".repeat(16));
        assert_eq!(check_nesting(&next), Ok(()));
    }
}
