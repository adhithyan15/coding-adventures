//! Slice a shipped `.adj` file down to its table's ENVELOPE.
//!
//! The `the_framing_envelope_never_reaches_an_answer*` tests pin the wording of
//! a table's envelope: the `source` / `locator` / `@trust` triple that the table
//! itself carries, as opposed to the one each `row` may carry for itself.
//! They used to do it with `adj.contains("    source ...\n    locator ...\n
//!     @trust(...)")` over the WHOLE file, which is only a substring search, so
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
//!     @trust(authoritative)             depth 1  <- the ENVELOPE
//! }                                     depth 1 -> 0
//! ```
//!
//! The envelope is therefore the `source` / `locator` / `@trust` lines that sit
//! at brace depth 1 inside the single `table` block. Indentation is not what
//! decides it (a mis-indented row field is still at depth 2); the exact
//! indentation is left in the returned text so a test can still pin the house
//! style.
//!
//! WHERE A TABLE CAN START. Per the grammar, `table_decl = "table" IDENT LBRACE
//! ... RBRACE` is a top-level statement only: a `table_row` holds nothing but
//! annotations, so a table never nests. The scan accepts `table` as a
//! declaration only in that exact shape (`table`, an identifier, `{`) and,
//! at top level, only when it begins a statement (start of file, or right
//! after a `}`). So `prior 0.1 for table` followed by some other block is not
//! mistaken for one. The same shape found at depth > 0 cannot parse, but it is
//! counted too, so a decoy hidden in a block still trips the "exactly one"
//! check instead of going unseen.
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

/// One significant token outside strings and comments.
#[derive(Debug, PartialEq)]
enum Tok {
    Word(String),
    Open,
    Close,
    /// A string literal.
    Str,
    /// Any other significant character.
    Other,
}

/// What the single scan learns about one line of comment-free text.
struct Line {
    text: String,
    depth_at_start: i32,
    starts_in_string: bool,
}

/// The table's envelope lines, comments removed, joined with `\n`, with each
/// line's original indentation kept and trailing whitespace trimmed.
///
/// ```text
/// "    source \"A.\"\n    locator \"https://x\"\n    @trust(authoritative)"
/// ```
///
/// Panics (with a message naming the problem) if `adj` has zero or more than
/// one `table` block, has unbalanced braces, the table has no envelope, or the
/// envelope repeats a `source`, `locator` or `trust` line.
pub fn table_envelope(adj: &str) -> String {
    let (lines, toks) = scan(adj);

    // Find declarations: `table IDENT {`, at the start of a statement when at
    // depth 0. Record the depth the table's body sits at and its line range.
    struct Decl {
        body_depth: i32,
        first_line: usize,
        last_line: usize,
    }
    let mut decls: Vec<Decl> = Vec::new();
    for (i, (t, _, depth)) in toks.iter().enumerate() {
        if *t != Tok::Word("table".into()) {
            continue;
        }
        let shaped = matches!(toks.get(i + 1), Some((Tok::Word(_), _, _)))
            && matches!(toks.get(i + 2), Some((Tok::Open, _, _)));
        if !shaped {
            continue;
        }
        // The same boundary rule at EVERY depth: a `rulebook` holds statements,
        // so inside one a statement also begins after `{`. A table-shaped
        // `table Word {` anywhere else is not skipped quietly, because a
        // skipped real table next to a counted decoy is exactly the confusion
        // this module exists to prevent.
        assert!(
            ends_statement(&toks, i),
            "ambiguous table-shaped text at line {}; cannot tell whether it is a declaration",
            toks[i].1 + 1
        );
        // The matching close brace: the first `}` taking depth back to `depth`.
        let close = toks[i + 2..]
            .iter()
            .find(|(t, _, d)| *t == Tok::Close && *d == depth + 1)
            .map(|(_, l, _)| *l)
            .expect("balanced braces were checked by the scan");
        decls.push(Decl {
            body_depth: depth + 1,
            first_line: toks[i + 2].1,
            last_line: close,
        });
    }
    assert!(
        decls.len() == 1,
        "expected exactly one `table` block in the .adj file, found {}",
        decls.len()
    );
    let d = &decls[0];

    // Envelope = lines that START at the table body's depth with an envelope
    // word, plus the continuation lines of a string they opened.
    let mut out: Vec<String> = Vec::new();
    let mut keeping = false;
    for (n, l) in lines.iter().enumerate() {
        if n <= d.first_line || n >= d.last_line {
            continue;
        }
        if l.starts_in_string {
            if keeping {
                out.push(l.text.trim_end().to_string());
            }
            continue;
        }
        let first = l.text.split_whitespace().next().unwrap_or("");
        // `@trust(x)` is the author annotation; `trust x` is the sugar for it
        // that a few files still use.
        let envelope_word = matches!(first, "source" | "locator" | "trust")
            || first.split('(').next() == Some("@trust");
        keeping = l.depth_at_start == d.body_depth && envelope_word;
        if keeping {
            out.push(l.text.trim_end().to_string());
        }
    }
    assert!(
        !out.is_empty(),
        "the `table` block has no envelope (`source`/`locator`/`@trust` at table level)"
    );
    // Count by TOKEN, not by line-leading word, so `source "A" source "B"` on
    // one line is caught too. Only words at the table body's own depth count;
    // a row's fields sit deeper. A line led by `cites` is skipped: a table-level
    // `cites "..." locator "..."` carries its own `locator` (a corroboration,
    // 55 shipped files), which is not the envelope's.
    for w in ["source", "locator", "trust"] {
        let n = toks
            .iter()
            .filter(|(t, l, dp)| {
                *dp == d.body_depth
                    && *l > d.first_line
                    && *l < d.last_line
                    && lines[*l].text.split_whitespace().next() != Some("cites")
                    && *t == Tok::Word(w.into())
            })
            .count();
        assert!(
            n <= 1,
            "the table envelope has {n} `{w}` lines; expected at most one"
        );
    }
    out.join("\n")
}

/// Whether the token BEFORE `toks[i]` ends a top-level statement, so that
/// `toks[i]` starts a new one: start of file, a `}`, a `{` (the first
/// statement inside a `rulebook`), or a complete
/// `import STRING` (`import_decl = "import" STRING ;`).
///
/// Other statements are NOT treated as boundaries because the grammar does not
/// make their end unambiguous from the token before: `prior`, `contributes`,
/// `relate`, `observe`, ... end in a term followed by `{ annotation }`, and a
/// term can itself be the word `table` (`prior 0.1 for table`); `use IDENT`,
/// `check` and `functional term` end in a bare word that is also valid
/// elsewhere. A `table Word {` after one of those panics as ambiguous, loudly.
fn ends_statement(toks: &[(Tok, usize, i32)], i: usize) -> bool {
    match i {
        0 => true,
        _ if matches!(toks[i - 1].0, Tok::Close | Tok::Open) => true,
        1 => false,
        _ => toks[i - 1].0 == Tok::Str && toks[i - 2].0 == Tok::Word("import".into()),
    }
}

/// ONE scan over `adj` that does all of: remove `%` comments, follow strings
/// (with backslash escapes, across lines), count brace depth, and emit tokens.
///
/// `%` starts a comment to end of line unless inside a string. A string is
/// `"..."` with `\` escaping the next character; a backslash immediately
/// before a newline does not carry the escape onto the next line, and the
/// comment state also ends at a newline, so the two states reset together.
/// Returns the comment-free lines and the tokens as `(token, line, depth)`,
/// where `depth` is the brace depth the token sits at: a `{` is recorded at the
/// depth OUTSIDE its block, a `}` at the depth INSIDE the block it closes.
fn scan(adj: &str) -> (Vec<Line>, Vec<(Tok, usize, i32)>) {
    let mut lines: Vec<Line> = Vec::new();
    let mut toks: Vec<(Tok, usize, i32)> = Vec::new();
    let mut depth: i32 = 0;
    let mut in_string = false;
    let mut escaped = false;
    let mut in_comment = false;
    let mut word = String::new();
    let mut cur = Line {
        text: String::new(),
        depth_at_start: 0,
        starts_in_string: false,
    };

    fn flush(word: &mut String, toks: &mut Vec<(Tok, usize, i32)>, line: usize, depth: i32) {
        if !word.is_empty() {
            toks.push((Tok::Word(std::mem::take(word)), line, depth));
        }
    }

    for c in adj.chars().chain(std::iter::once('\n')) {
        let line = lines.len();
        if c == '\n' {
            flush(&mut word, &mut toks, line, depth);
            in_comment = false;
            escaped = false;
            let next = Line {
                text: String::new(),
                depth_at_start: depth,
                starts_in_string: in_string,
            };
            lines.push(std::mem::replace(&mut cur, next));
            continue;
        }
        if in_comment {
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
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        flush(&mut word, &mut toks, line, depth);
        match c {
            '%' => {
                in_comment = true;
                cur.text.pop();
            }
            '"' => {
                in_string = true;
                toks.push((Tok::Str, line, depth));
            }
            '{' => {
                toks.push((Tok::Open, line, depth));
                depth += 1;
            }
            '}' => {
                depth -= 1;
                assert!(depth >= 0, "unbalanced `}}` in .adj text");
                toks.push((Tok::Close, line, depth + 1));
            }
            c if c.is_whitespace() => {}
            _ => toks.push((Tok::Other, line, depth)),
        }
    }
    assert!(!in_string, "unterminated string in .adj text");
    assert_eq!(depth, 0, "unbalanced `{{` in .adj text");
    (lines, toks)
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
    fn the_annotation_spelling_is_part_of_the_envelope() {
        let adj = "table t {\n    columns a\n    row (x) {\n    @trust(inferred)\n    }\n    source \"E\"\n    @trust(secondary)\n}\n";
        assert_eq!(
            table_envelope(adj),
            "    source \"E\"\n    @trust(secondary)"
        );
    }

    #[test]
    #[should_panic(expected = "2 `trust` lines")]
    fn a_repeated_annotation_in_the_envelope_panics() {
        let adj = "table t {\n    columns a\n    source \"E\"\n    @trust(secondary)\n    trust inferred\n}\n";
        table_envelope(adj);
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
    #[should_panic(expected = "no envelope")]
    fn commented_envelope_is_not_an_envelope() {
        let adj = "table t {\n    columns a\n    % source \"E\"\n    % locator \"L\"\n    % trust consensus\n}\n";
        table_envelope(adj);
    }

    #[test]
    #[should_panic(expected = "ambiguous table-shaped text at line 1")]
    fn the_word_table_ending_a_statement_before_a_block_is_ambiguous() {
        // Tokens: `table rule {` -- table-shaped, but after `for`, no boundary.
        let adj = "prior 0.1 for table\nrule {\n    source \"E\"\n    locator \"L\"\n    trust consensus\n}\n";
        table_envelope(adj);
    }

    #[test]
    #[should_panic(expected = "ambiguous table-shaped text at line 3")]
    fn a_table_after_a_non_boundary_statement_is_ambiguous_not_skipped() {
        let adj = format!("use dict\n{GOOD}");
        table_envelope(&adj);
    }

    #[test]
    fn the_word_table_in_another_statement_does_not_hide_the_real_table() {
        let adj = format!("{GOOD}prior 0.1 for table\n");
        assert!(table_envelope(&adj).contains("https://env"));
    }

    #[test]
    #[should_panic(expected = "ambiguous table-shaped text")]
    fn a_nested_table_after_a_non_boundary_is_ambiguous() {
        let adj = format!(
            "{GOOD}rulebook r {{\n    use dict\n    table d {{\n        source \"s\"\n    }}\n}}\n"
        );
        table_envelope(&adj);
    }

    #[test]
    #[should_panic(expected = "exactly one `table` block")]
    fn a_table_first_in_a_rulebook_is_counted() {
        let adj =
            format!("{GOOD}rulebook r {{\n    table d {{\n        source \"s\"\n    }}\n}}\n");
        table_envelope(&adj);
    }

    #[test]
    fn a_cites_annotations_own_locator_is_not_an_envelope_field() {
        let adj = "table t {\n    columns a\n    cites \"C\" locator \"CL\"\n    source \"E\"\n    locator \"L\"\n    trust consensus\n}\n";
        assert!(!table_envelope(adj).contains("CL"));
    }

    #[test]
    #[should_panic(expected = "2 `source` lines")]
    fn two_source_words_on_one_line_are_caught() {
        let adj = "table t {\n    columns a\n    source \"A\" source \"B\"\n    locator \"L\"\n    trust consensus\n}\n";
        table_envelope(adj);
    }

    #[test]
    fn a_table_after_an_import_is_a_declaration() {
        let adj = format!("import \"states-of-matter.adj\"\n\n{GOOD}");
        assert!(table_envelope(&adj).contains("https://env"));
    }

    #[test]
    #[should_panic(expected = "2 `source` lines")]
    fn a_repeated_envelope_field_panics() {
        let adj = "table t {\n    columns a\n    source \"E\"\n    locator \"L\"\n    trust consensus\n    source \"LATER\"\n}\n";
        table_envelope(adj);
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
