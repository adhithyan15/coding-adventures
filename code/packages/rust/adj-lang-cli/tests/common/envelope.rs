//! Slice a shipped `.adj` file down to its table's ENVELOPE.
//!
//! The `the_framing_envelope_never_reaches_an_answer*` tests pin the wording of
//! a table's envelope: the `source` / `locator` / `trust` triple that the table
//! itself carries, as opposed to the one each `row` may carry for itself.
//! They used to do it with `adj.contains("    source ...\n    locator ...\n
//!     trust ...")` over the WHOLE file, which is only a substring search, so
//! it passed whenever those bytes appeared ANYWHERE: inside a row block that
//! happened to be indented four spaces, inside a second `table`, or inside a
//! `%` comment. The pin said "the table's envelope reads X" and proved only
//! "the file mentions X somewhere" (issue #15184).
//!
//! This module reads the STRUCTURE instead. The shape it relies on is the
//! grammar's `table_decl` (`code/grammars/adj_lang/adj_lang.grammar`):
//!
//! ```text
//! table NAME {                          depth 0 -> 1
//!     columns a, b                      depth 1  (not an envelope field)
//!     row (x, y) {                      depth 1 -> 2
//!         source "row's own span"       depth 2  (a ROW's annotation: ignored)
//!     }                                 depth 2 -> 1
//!     source "the framing sentence"     depth 1  <- the ENVELOPE
//!     locator "https://..."             depth 1  <- the ENVELOPE
//!     trust authoritative               depth 1  <- the ENVELOPE
//! }                                     depth 1 -> 0
//! ```
//!
//! The envelope is therefore the `source` / `locator` / `trust` lines that sit
//! at brace depth 1 inside the single `table` block. Indentation is not what
//! decides it (a mis-indented row field is still at depth 2); the exact
//! indentation is left in the returned text so a test can still pin the house
//! style.
//!
//! COMMENTS. `%` starts a comment to the end of the line, except inside a
//! string, where it is just a character (`source "50% of cases"`). The scan
//! below tracks string state character by character, across lines, with
//! backslash escapes, exactly as the lexer's `STRING` token does, so a `%`
//! inside a string never truncates it and a `"` inside a comment never opens
//! one. Unlike `common::adj_code_lines` this keeps string CONTENTS, because
//! the point here is to compare them.
//!
//! FAILS LOUDLY. Zero or several `table` blocks, unbalanced braces, or no
//! envelope fields all panic with a message saying which, because a test that
//! silently pins "nothing" is the defect this file exists to remove.
//!
//! Test crates include this with `#[path = "common/envelope.rs"] mod envelope;`
//! and call `envelope::table_envelope`, so it is never dead code there.

/// The table's envelope lines, comments removed, joined with `\n`, with each
/// line's original indentation kept and trailing whitespace trimmed.
///
/// ```text
/// "    source \"A.\"\n    locator \"https://x\"\n    trust authoritative"
/// ```
///
/// Panics (with a message naming the problem) if `adj` has zero or more than
/// one `table` block, has unbalanced braces, or the table has no envelope.
pub fn table_envelope(adj: &str) -> String {
    let code = strip_comments(adj);

    // Per-line facts, from one scan that knows about strings and braces.
    struct Line {
        text: String,
        depth_at_start: i32,
        starts_in_string: bool,
        in_table_at_start: bool,
    }

    let mut lines: Vec<Line> = Vec::new();
    let mut depth: i32 = 0;
    let mut in_string = false;
    let mut escaped = false;
    let mut tables = 0usize;
    // Depth at which the single table's body opens; `Some` while inside it.
    let mut table_open_depth: Option<i32> = None;
    let mut awaiting_table_brace = false;
    let mut word = String::new();

    let mut cur = Line {
        text: String::new(),
        depth_at_start: 0,
        starts_in_string: false,
        in_table_at_start: false,
    };

    // A word is complete when a non-identifier character arrives.
    fn is_ident(c: char) -> bool {
        c.is_ascii_alphanumeric() || c == '_'
    }

    for c in code.chars().chain(std::iter::once('\n')) {
        if !in_string && is_ident(c) {
            word.push(c);
        } else {
            if word == "table" && depth == 0 && table_open_depth.is_none() {
                // `table` as a whole word at top level: a table declaration.
                tables += 1;
                awaiting_table_brace = true;
            } else if word == "table" && depth > 0 && table_open_depth.is_some() {
                // A nested `table` word outside a string is not valid in any
                // shipped file; count it so it fails loudly rather than hide.
                tables += 1;
            }
            word.clear();
        }
        if c == '\n' {
            lines.push(std::mem::replace(
                &mut cur,
                Line {
                    text: String::new(),
                    depth_at_start: depth,
                    starts_in_string: in_string,
                    in_table_at_start: table_open_depth.is_some(),
                },
            ));
            continue;
        }
        cur.text.push(c);
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' => {
                if awaiting_table_brace {
                    awaiting_table_brace = false;
                    table_open_depth = Some(depth);
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                assert!(depth >= 0, "unbalanced `}}` in .adj text");
                if table_open_depth == Some(depth) {
                    // The table block just closed. Later blocks are not in it.
                    table_open_depth = None;
                    // Remember a table was seen even though we left it.
                }
            }
            _ => {}
        }
    }
    assert!(!in_string, "unterminated string in .adj text");
    assert_eq!(depth, 0, "unbalanced `{{` in .adj text");
    assert!(
        tables == 1,
        "expected exactly one `table` block in the .adj file, found {tables}"
    );

    // Envelope = lines that START at depth (table body) with an envelope word,
    // plus the continuation lines of a string they opened.
    let mut out: Vec<String> = Vec::new();
    let mut keeping = false;
    for l in &lines {
        if l.starts_in_string {
            if keeping {
                out.push(l.text.trim_end().to_string());
            }
            continue;
        }
        let first = l.text.split_whitespace().next().unwrap_or("");
        keeping = l.in_table_at_start
            && l.depth_at_start == 1
            && matches!(first, "source" | "locator" | "trust");
        if keeping {
            out.push(l.text.trim_end().to_string());
        }
    }
    assert!(
        !out.is_empty(),
        "the `table` block has no envelope (`source`/`locator`/`trust` at table level)"
    );
    out.join("\n")
}

/// `adj` with every `%` comment removed and string contents left intact.
///
/// A comment runs from `%` to the end of the line, unless the `%` is inside a
/// string. Comment-only lines become empty lines, so line structure survives.
fn strip_comments(adj: &str) -> String {
    let mut out = String::with_capacity(adj.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut in_comment = false;
    for c in adj.chars() {
        if c == '\n' {
            in_comment = false;
            escaped = false;
            out.push('\n');
            continue;
        }
        if in_comment {
            continue;
        }
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            out.push(c);
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '%' => in_comment = true,
            _ => out.push(c),
        }
    }
    // Blank lines left by comment-only lines carry trailing spaces we trim
    // later; trailing spaces before a comment are handled by `trim_end`.
    out
}

#[cfg(test)]
mod tests {
    use super::table_envelope;

    const GOOD: &str = "\
% header with source \"x\"
table t {
    columns a, b
    row (x, y) {
        % row comment
        source \"row span\"
        locator \"https://row\"
    }
    source \"Frame % one.\"   % trailing comment
    locator \"https://env\"
    trust authoritative
}
";

    #[test]
    fn slices_only_the_table_level_fields() {
        assert_eq!(
            table_envelope(GOOD),
            "    source \"Frame % one.\"\n    locator \"https://env\"\n    trust authoritative"
        );
    }

    #[test]
    fn percent_inside_a_string_is_not_a_comment() {
        assert!(table_envelope(GOOD).contains("Frame % one."));
    }

    #[test]
    fn row_fields_are_excluded_even_when_indented_like_the_envelope() {
        let adj = "table t {\n    columns a\n    row (x) {\n    source \"S\"\n    locator \"L\"\n    trust consensus\n    }\n    source \"E\"\n    locator \"M\"\n    trust consensus\n}\n";
        assert_eq!(
            table_envelope(adj),
            "    source \"E\"\n    locator \"M\"\n    trust consensus"
        );
    }

    #[test]
    fn multi_line_strings_are_kept_whole() {
        let adj = "table t {\n    columns a\n    source \"line one\nline two\"\n    locator \"L\"\n    trust consensus\n}\n";
        assert_eq!(
            table_envelope(adj),
            "    source \"line one\nline two\"\n    locator \"L\"\n    trust consensus"
        );
    }

    #[test]
    fn braces_inside_strings_do_not_change_depth() {
        let adj = "table t {\n    columns a\n    row (x) {\n        source \"} {\"\n    }\n    source \"E }\"\n    locator \"L\"\n    trust consensus\n}\n";
        assert!(table_envelope(adj).contains("E }"));
    }

    #[test]
    fn commented_envelope_is_not_an_envelope() {
        let adj = "table t {\n    columns a\n    % source \"E\"\n    % locator \"L\"\n    % trust consensus\n}\n";
        let r = std::panic::catch_unwind(|| table_envelope(adj));
        assert!(r.is_err());
    }

    #[test]
    #[should_panic(expected = "exactly one `table` block")]
    fn two_tables_panic() {
        let adj = format!("{GOOD}{GOOD}");
        table_envelope(&adj);
    }

    #[test]
    #[should_panic(expected = "exactly one `table` block")]
    fn no_table_panics() {
        table_envelope("import \"x.adj\"\n");
    }

    #[test]
    #[should_panic(expected = "no envelope")]
    fn table_without_envelope_panics() {
        table_envelope("table t {\n    columns a\n    row (x) {\n        source \"S\"\n    }\n}\n");
    }

    #[test]
    #[should_panic(expected = "unbalanced")]
    fn unbalanced_braces_panic() {
        table_envelope("table t {\n    columns a\n");
    }
}
