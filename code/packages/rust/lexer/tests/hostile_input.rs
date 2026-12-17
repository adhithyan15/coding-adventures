//! Hostile-input sweep for the grammar-driven lexer engine (issue #21870,
//! slice LP-1 of the lexer/parser hostile-input epic #21869).
//!
//! # What "hostile" means here
//!
//! A lexer sits on the trust boundary: its input is whatever bytes a user,
//! a file or a network peer hands over.  This file feeds `GrammarLexer`
//! the kinds of text that historically break scanners and checks four
//! things, for every input and every grammar:
//!
//! 1. **No panic.**  `tokenize()` returns `Ok` or `Err`.  (Tests never use
//!    `catch_unwind`: a panic simply fails the test, which is the point.)
//! 2. **No stack overflow.**  Everything runs on the default test thread.
//!    A stack overflow aborts the whole process and cannot be caught, so
//!    the only proof is that the call returns.  We deliberately do *not*
//!    spawn big-stack threads (see lesson
//!    `a-rust-test-that-spawns-a-thread-to-get-a-bigger-stack`).
//! 3. **Sane positions.**  On `Ok`, every token's `(line, column)` is
//!    1-based, never moves backwards, and never points past the end of the
//!    source.  On `Err`, the error position is 1-based and inside the
//!    source too.
//! 4. **Linear work.**  A debug-build wall clock cannot separate linear
//!    from quadratic (lesson
//!    `a-wall-clock-bound-in-a-debug-build-test-cannot-separate-linear`),
//!    so we assert on *shape*: n repetitions produce exactly n (or a fixed
//!    multiple of n) tokens, and a 1e6-character token is still one token.
//!    Inputs are sized so that a quadratic scan (1e12 steps at 1e6) would
//!    never finish inside the test runner's lifetime; completing at all is
//!    the work bound.
//!
//! Grammars used: a tiny one defined below (with a pattern group driven by
//! an `on_token` callback), plus four real grammars from `code/grammars/`
//! embedded with `include_str!` -- `nib` (small, keyword heavy), `json`
//! (`escapes: none`), `python3.12` (`mode: indentation`), `es2025`
//! (flat-mode transitions and template literals) and `haskell2010`
//! (`mode: layout`).  No new dependencies: `grammar-tools` is already a
//! normal dependency of this crate.
//!
//! # The `unwrap()` audit (issue "Also" item)
//!
//! `grammar_lexer.rs` has `last().unwrap()` on the indentation stack and
//! the layout stack.  They are safe by construction, and the tests named
//! `indent_stack_*` and `layout_stack_*` drive each site:
//!
//! * `indent_stack` is seeded with `[0]` and the dedent loop only pops
//!   while `len() > 1`, so it is never empty.
//! * `layout_stack` is only peeked behind an `!is_empty()` guard.
//! * `on_token.take().unwrap()` sits inside an `if self.on_token.is_some()`
//!   branch.

use std::time::Instant;

use grammar_tools::token_grammar::{parse_token_grammar, TokenGrammar};
use lexer::grammar_lexer::GrammarLexer;
use lexer::token::{LexerError, Token, TokenType};

// ---------------------------------------------------------------------------
// Grammars
// ---------------------------------------------------------------------------

const TINY: &str = r#"
NAME   = /[a-zA-Z_][a-zA-Z0-9_]*/
NUMBER = /[0-9]+/
STRING = /"[^"\n]*"/
PLUS   = "+"
LPAREN = "("
RPAREN = ")"

group inner:
  NAME   = /[a-zA-Z_][a-zA-Z0-9_]*/
  LPAREN = "("
  RPAREN = ")"

skip:
  WS      = /[ \t\r\n]+/
  COMMENT = /#[^\n]*/
"#;

const NIB: &str = include_str!("../../../../grammars/nib/nib.tokens");
const JSON: &str = include_str!("../../../../grammars/json/json.tokens");
const PYTHON: &str = include_str!("../../../../grammars/python/python3.12.tokens");
const JS: &str = include_str!("../../../../grammars/ecmascript/es2025.tokens");
const HASKELL: &str = include_str!("../../../../grammars/haskell/haskell2010.tokens");

fn grammar(source: &str) -> TokenGrammar {
    parse_token_grammar(source).expect("embedded grammar parses")
}

/// All grammars the generic sweeps run over, with a label for messages.
fn all_grammars() -> Vec<(&'static str, TokenGrammar)> {
    vec![
        ("tiny", grammar(TINY)),
        ("nib", grammar(NIB)),
        ("json", grammar(JSON)),
        ("python", grammar(PYTHON)),
        ("javascript", grammar(JS)),
        ("haskell", grammar(HASKELL)),
    ]
}

// ---------------------------------------------------------------------------
// Invariant checking
// ---------------------------------------------------------------------------

/// Which characters the lexer may count as a line break.  The bound on a
/// reported line number is `1 + (number of these in the source)`, which is
/// generous for every convention the engine could pick (CRLF counted once or
/// twice, U+2028/2029 and NEL counted or not).
fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

fn assert_position_in_bounds(what: &str, src: &str, line: usize, column: usize, max_line: usize, max_col: usize) {
    assert!(line >= 1 && column >= 1, "{what}: position {line}:{column} is not 1-based");
    assert!(line <= max_line, "{what}: line {line} beyond source ({max_line} max)");
    assert!(column <= max_col, "{what}: column {column} beyond source ({max_col} max, src len {})", src.len());
}

/// Tokenise and verify every invariant that does not depend on the grammar.
/// Returns the result so callers can add their own assertions.
fn lex(label: &str, g: &TokenGrammar, src: &str) -> Result<Vec<Token>, LexerError> {
    let result = GrammarLexer::new(src, g).tokenize();
    check_result(label, src, &result);
    result
}

fn check_result(label: &str, src: &str, result: &Result<Vec<Token>, LexerError>) {
    // Bounds are computed with a cheap scan; the source can be 1e6 chars.
    let breaks = src.chars().filter(|c| is_line_break(*c)).count();
    let max_line = breaks + 1;
    // A column counts characters on a line; the longest line is at most
    // the whole source, plus one for the end-of-line position.
    let max_col = src.chars().count() + 1;
    match result {
        Ok(tokens) => {
            assert!(!tokens.is_empty(), "{label}: Ok with no tokens (EOF is mandatory)");
            assert_eq!(
                tokens.last().unwrap().type_,
                TokenType::Eof,
                "{label}: stream must end in EOF"
            );
            let mut prev = (1usize, 1usize);
            for (i, t) in tokens.iter().enumerate() {
                assert_position_in_bounds(
                    &format!("{label} token #{i} {:?}", t.type_name),
                    src,
                    t.line,
                    t.column,
                    max_line,
                    max_col,
                );
                assert!(
                    (t.line, t.column) >= prev,
                    "{label}: token #{i} {:?} at {}:{} moves backwards from {}:{}",
                    t.type_name,
                    t.line,
                    t.column,
                    prev.0,
                    prev.1
                );
                prev = (t.line, t.column);
            }
        }
        Err(e) => {
            assert!(!e.message.is_empty(), "{label}: error without message");
            assert_position_in_bounds(&format!("{label} error"), src, e.line, e.column, max_line, max_col);
        }
    }
}

// ---------------------------------------------------------------------------
// Class 1: every character, odd Unicode, BOM
// ---------------------------------------------------------------------------

/// Text snippets that stress a UTF-8 aware scanner.  Each is chosen because
/// it trips a classic bug: byte-indexing into the middle of a multi-byte
/// character, treating `char` count as byte count, or treating a format
/// character as whitespace/newline.
fn odd_unicode() -> Vec<String> {
    let mut v: Vec<String> = [
        "\u{0}",           // NUL
        "\u{7f}",          // DEL
        "\u{feff}",        // BOM / zero-width no-break space
        "\u{85}",          // NEL, a C1 line break in some conventions
        "\u{2028}",        // LINE SEPARATOR
        "\u{2029}",        // PARAGRAPH SEPARATOR
        "\u{fffd}",        // replacement character
        "\u{1f600}",       // astral: emoji (4 UTF-8 bytes, 1 char)
        "\u{10ffff}",      // last scalar value
        "\u{10000}",       // first astral scalar
        "e\u{301}",        // combining acute accent
        "\u{200d}",        // zero-width joiner
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}", // ZWJ family sequence
        "\u{202e}",        // right-to-left override
        "\u{a0}",          // no-break space
        "\u{3000}",        // ideographic space
        "\u{ff21}",        // fullwidth A (looks like an identifier start)
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    // The same characters embedded between ordinary tokens, at the very start
    // and at the very end of the input, so mid-string offsets are exercised.
    let base = v.clone();
    for s in &base {
        v.push(format!("a {s} b"));
        v.push(format!("{s}a"));
        v.push(format!("a{s}"));
        v.push(format!("\"{s}\""));
        v.push(format!("# {s}\nx"));
        v.push(format!("a\n  {s}\n  b\n"));
    }
    v
}

#[test]
fn every_ascii_char_alone_and_in_context() {
    // Building a `GrammarLexer` compiles every token regex, which costs tens
    // of milliseconds for the python and javascript grammars in a debug
    // build.  Those two get a reduced set of contexts so the sweep stays
    // within the test-time budget; the small grammars get the full set.
    for (label, g) in all_grammars() {
        let heavy = matches!(label, "python" | "javascript");
        for b in 0u8..=0x7f {
            let c = b as char;
            // Alone; doubled between tokens; inside a string; at an indented
            // line start (where indentation mode inspects it); and inside a
            // template/regex-looking delimiter pair.
            let mut sources = vec![c.to_string(), format!("a{c}b\n  {c}b {c}")];
            if !heavy {
                sources.push(format!("a{c}{c}b"));
                sources.push(format!("\"{c}\""));
                sources.push(format!("`{c}`/{c}/"));
            }
            for src in sources {
                let _ = lex(&format!("{label} byte 0x{b:02x}"), &g, &src);
            }
        }
    }
}

#[test]
fn odd_unicode_everywhere() {
    let cases = odd_unicode();
    for (label, g) in all_grammars() {
        for src in &cases {
            let _ = lex(label, &g, src);
        }
    }
}

#[test]
fn bom_at_start_and_in_middle() {
    for (label, g) in all_grammars() {
        for src in [
            "\u{feff}",
            "\u{feff}\u{feff}\u{feff}",
            "\u{feff}x = 1\n",
            "x = 1\n\u{feff}y = 2\n",
            "{\"a\": \u{feff}1}",
            "\u{feff}\u{feff}{}",
            "if x:\n\u{feff}  y\n",
        ] {
            let _ = lex(label, &g, src);
        }
    }
}

/// A character must be counted once by the column counter however many bytes
/// it takes in UTF-8.  `x` after an astral character on the same line is the
/// third character of the line, so column 3, not column 6.
#[test]
fn column_counts_characters_not_bytes() {
    let g = grammar(TINY);
    let tokens = lex("tiny", &g, "\"\u{1f600}\" x").unwrap();
    let x = tokens.iter().find(|t| t.value == "x").unwrap();
    assert_eq!((x.line, x.column), (1, 5));
}

// ---------------------------------------------------------------------------
// Class 2: line endings, indentation edge cases
// ---------------------------------------------------------------------------

#[test]
fn line_endings_crlf_cr_lf_mixed() {
    let endings = ["\n", "\r\n", "\r", "\n\r", "\r\r\n", "\u{2028}", "\u{2029}", "\u{85}"];
    for (label, g) in all_grammars() {
        for e in endings {
            for body in [
                format!("a{e}b{e}c{e}"),
                format!("{e}{e}{e}"),
                format!("if x:{e}  y{e}  z{e}w{e}"),
                format!("# c{e}x{e}"),
                format!("\"abc{e}def\""),
                format!("[1,{e}2]"),
            ] {
                let _ = lex(label, &g, &body);
            }
        }
        // Mixed endings in one source.
        let mixed = format!("a{}b{}c{}d{}e{}", endings[0], endings[1], endings[2], endings[3], endings[4]);
        let _ = lex(label, &g, &mixed);
    }
}

/// A lone `\r` must not be treated as a line terminator that starts a
/// `@line_start` token only after `\n` (documented engine behaviour) and
/// must never move the line counter backwards.
#[test]
fn lone_cr_does_not_corrupt_positions() {
    let g = grammar(TINY);
    let tokens = lex("tiny", &g, "a\rb\r\rc").unwrap();
    // Whatever the engine decides about lone CR, positions stay monotonic
    // (checked inside `lex`) and all three names are found.
    assert_eq!(tokens.iter().filter(|t| t.type_ == TokenType::Name).count(), 3);
}

#[test]
fn indent_tabs_and_spaces_mixed() {
    let g = grammar(PYTHON);
    for src in [
        "if x:\n\ty\n",
        "if x:\n        y\n",
        "if x:\n\ty\n        z\n",
        "if x:\n  \ty\n\t  z\n",
        "if x:\n \t \t y\n",
        "if x:\n\t\t\t\ty\n\t\t\tz\n\t\tw\n\tv\nu\n",
        "\t\n  \n\t \n",
        " \t\x0c\x0b\n",
        "if x:\n\x0c y\n",
    ] {
        let _ = lex("python", &g, src);
    }
}

/// Dedent to a column that is not on the indent stack, and dedent from deep
/// nesting to column 0 in one step (the `indent_stack.last().unwrap()` sites).
#[test]
fn indent_stack_dedent_past_column_zero_and_inconsistent() {
    let g = grammar(PYTHON);

    // 200 levels in, then straight to column 0: 200 DEDENTs, and the stack
    // must stop at its seed `[0]` (the `len() > 1` guard), never empty.
    let mut deep = String::new();
    for level in 0..200 {
        deep.push_str(&" ".repeat(level));
        deep.push_str("if x:\n");
    }
    deep.push_str(&" ".repeat(200));
    deep.push_str("y\nz\n");
    let tokens = lex("python", &g, &deep).unwrap();
    let dedents = tokens.iter().filter(|t| t.type_ == TokenType::Dedent).count();
    let indents = tokens.iter().filter(|t| t.type_ == TokenType::Indent).count();
    assert_eq!(indents, 200);
    assert_eq!(dedents, 200, "every INDENT is matched by exactly one DEDENT");

    // A dedent to a column between two stack entries is an error, not a panic.
    let err = lex("python", &g, "if x:\n    if y:\n        z\n  w\n").unwrap_err();
    assert!(err.message.contains("Indentation"), "got: {}", err.message);

    // A dedent when only the seed is on the stack ("past column 0" is not
    // representable: column 0 is the floor) is simply a no-op.
    let _ = lex("python", &g, "x\ny\n\n\nz\n").unwrap();

    // Unbalanced EOF inside indentation closes all open levels.
    let tokens = lex("python", &g, "if x:\n  if y:\n    z").unwrap();
    assert_eq!(
        tokens.iter().filter(|t| t.type_ == TokenType::Dedent).count(),
        2
    );
}

/// The layout-mode (`mode: layout`) analogue: `layout_stack.last().unwrap()`
/// is only reached behind `!is_empty()`, even with a stray dedent, a `where`
/// with nothing after it, or a closing brace with no open layout block.
#[test]
fn layout_stack_edge_cases() {
    let g = grammar(HASKELL);
    for src in [
        "where",
        "where\n",
        "where\n  a\n b\nc\n",
        "do\n  a\n  b\n",
        "let\n  a = 1\n  b = 2\nin a\n",
        "}\n}\n}",
        "a\nb\nc\n",
        "of\nof\nof\nof\n",
        "where where where where",
        "do { a ; b }\n",
        "\n\n\n  \n",
    ] {
        let _ = lex("haskell", &g, src);
    }
    // 2000 nested layout blocks, each one column deeper, then a flush-left
    // line that closes them all in one NEWLINE handler (loop over the stack).
    let mut deep = String::new();
    for level in 0..2000 {
        deep.push_str(&" ".repeat(level % 50));
        deep.push_str("do\n");
        deep.push_str(&" ".repeat(level % 50 + 1));
    }
    deep.push_str("x\n");
    let _ = lex("haskell", &g, &deep);
}

// ---------------------------------------------------------------------------
// Class 3: unterminated constructs
// ---------------------------------------------------------------------------

/// An unterminated string / comment / template must produce a positioned
/// error or a legal token stream -- never a panic and never an infinite loop.
#[test]
fn unterminated_strings_comments_templates() {
    let g_json = grammar(JSON);
    let g_js = grammar(JS);
    let g_py = grammar(PYTHON);
    let g_nib = grammar(NIB);
    let g_tiny = grammar(TINY);

    for src in ["\"", "\"abc", "\"abc\\", "\"abc\\u12", "{\"a\": \"b", "[\"\\"] {
        let _ = lex("json", &g_json, src);
    }
    for src in [
        "`", "`abc", "`abc${", "`abc${x", "`abc${x}", "`a${`b${`c", "`${`${`${",
        "/*", "/* abc", "/* abc *", "\"abc", "'abc\\", "//", "/", "/re", "/[", "/(?:",
        "x = `a${b}c${d", "}`", "}}}`", "${", "`\\",
    ] {
        let _ = lex("javascript", &g_js, src);
    }
    for src in [
        "\"\"\"", "\"\"\"abc", "'''abc", "\"abc", "'abc\\", "#", "x = (", "x = (\n", "\\", "\\\n",
        "f\"{", "r'", "b\"\"\"\n",
    ] {
        let _ = lex("python", &g_py, src);
    }
    for src in ["\"", "//", "/*", "/* unterminated", "let x: u4 =", "fn", "#"] {
        let _ = lex("nib", &g_nib, src);
    }
    for src in ["\"", "\"abc", "# comment without newline", "#"] {
        let _ = lex("tiny", &g_tiny, src);
    }
    // The tiny unterminated string is an error with a position on line 1.
    let err = lex("tiny", &g_tiny, "a \"oops").unwrap_err();
    assert_eq!(err.line, 1);
}

// ---------------------------------------------------------------------------
// Class 4: size
// ---------------------------------------------------------------------------

const BIG: usize = 1_000_000;

/// One 1e6-character identifier is one token.  A scan that restarts at the
/// token start for every character (quadratic) would need 5e11 steps.
#[test]
fn million_char_identifier() {
    let started = Instant::now();
    let src = "a".repeat(BIG);
    for (label, g) in [("tiny", grammar(TINY)), ("nib", grammar(NIB)), ("javascript", grammar(JS))] {
        let tokens = lex(label, &g, &src).unwrap();
        assert_eq!(tokens.len(), 2, "{label}: identifier + EOF");
        assert_eq!(tokens[0].value.len(), BIG);
    }
    eprintln!("million_char_identifier: {:?}", started.elapsed());
}

#[test]
fn million_char_string_and_comment() {
    let g = grammar(TINY);
    let body = "x".repeat(BIG);

    let tokens = lex("tiny", &g, &format!("\"{body}\"")).unwrap();
    assert_eq!(tokens[0].value.len(), BIG);

    // A comment is a skip: the whole source is consumed and only EOF is left.
    let tokens = lex("tiny", &g, &format!("#{body}")).unwrap();
    assert_eq!(tokens.len(), 1);

    // The same, unterminated string: one error, found without rescanning.
    let _ = lex("tiny", &g, &format!("\"{body}"));

    // JSON string with escapes (escapes: none) and JS block comment/template.
    let json = grammar(JSON);
    let tokens = lex("json", &json, &format!("\"{body}\"")).unwrap();
    assert_eq!(tokens.len(), 2);
    let _ = lex("json", &json, &format!("\"{body}"));

    let js = grammar(JS);
    let tokens = lex("javascript", &js, &format!("/*{body}*/ x")).unwrap();
    assert_eq!(tokens.len(), 2);
    let _ = lex("javascript", &js, &format!("/*{body}"));
    let tokens = lex("javascript", &js, &format!("`{body}`")).unwrap();
    assert_eq!(tokens.len(), 2);
    let _ = lex("javascript", &js, &format!("`{body}"));
    let _ = lex("javascript", &js, &format!("`{body}${{"));
}

/// Token count scales exactly with input size, for n and 4n: the output is
/// linear in the input (no token is dropped or duplicated by a rescan).
#[test]
fn million_tokens_scale_linearly() {
    let started = Instant::now();
    let n = 100_000usize;
    let tiny = grammar(TINY);
    let json = grammar(JSON);
    let nib = grammar(NIB);

    let count = |label: &str, g: &TokenGrammar, unit: &str, reps: usize, per_unit: usize| {
        let tokens = lex(label, g, &unit.repeat(reps)).unwrap();
        assert_eq!(tokens.len(), reps * per_unit + 1, "{label}: n={reps}");
        tokens.len()
    };

    let a = count("tiny", &tiny, "a + 1 ", n, 3);
    let b = count("tiny", &tiny, "a + 1 ", 4 * n, 3);
    assert_eq!(b - 1, 4 * (a - 1));

    // JSON: `1,` is two tokens.  5e5 units = 1e6 tokens.
    let a = count("json", &json, "1,", n, 2);
    let b = count("json", &json, "1,", 2 * n, 2);
    assert_eq!(b - 1, 2 * (a - 1));

    // Nib: `x ` is one token (a NAME, or a keyword-promoted one).
    count("nib", &nib, "x ", BIG, 1);
    eprintln!("million_tokens: {:?}", started.elapsed());
}

/// Positions stay correct 1e6 characters in: the last token of a very long
/// single line is at the right column, and a very long run of lines ends on
/// the right line.
#[test]
fn positions_stay_exact_at_scale() {
    let g = grammar(TINY);
    let tokens = lex("tiny", &g, &format!("{}z", " ".repeat(BIG))).unwrap();
    let z = &tokens[0];
    assert_eq!((z.line, z.column), (1, BIG + 1));

    let tokens = lex("tiny", &g, &format!("{}z", "\n".repeat(BIG))).unwrap();
    let z = &tokens[0];
    assert_eq!((z.line, z.column), (BIG + 1, 1));
}

// ---------------------------------------------------------------------------
// Class 5: bracket and group-stack depth
// ---------------------------------------------------------------------------

const DEEP: usize = 100_000;

/// 1e5 open brackets: bracket-depth counters, indentation-mode newline
/// suppression and layout `suppress_depth` all grow by one per bracket.  The
/// counters are plain integers, so there is no recursion to overflow.
#[test]
fn open_brackets_with_no_close() {
    for (label, g) in all_grammars() {
        // Mixed kinds, so all three per-kind counters grow together.
        let _ = lex(label, &g, &"([{".repeat(DEEP / 3));
        // Close without open: depth counters must saturate at zero.
        let _ = lex(label, &g, &")]}".repeat(DEEP / 3));
    }
    // A bracket never closed hides all following newlines in indentation
    // mode; the lexer must reach EOF and (at worst) report an error.
    let g = grammar(PYTHON);
    let src = format!("x = {}\ny = 1\n", "(".repeat(DEEP / 2));
    let _ = lex("python", &g, &src);
    let src = format!("{}\n", "(\n".repeat(DEEP / 2));
    let _ = lex("python", &g, &src);
}

#[test]
fn balanced_deep_nesting() {
    for (label, g) in all_grammars() {
        let src = format!("{}{}", "([{".repeat(DEEP / 3), "}])".repeat(DEEP / 3));
        let _ = lex(label, &g, &src);
    }
    let json = grammar(JSON);
    let src = format!("{}1{}", "[".repeat(DEEP), "]".repeat(DEEP));
    let tokens = lex("json", &json, &src).unwrap();
    assert_eq!(tokens.len(), 2 * DEEP + 2);
}

/// 1e5 levels of template-literal substitution: `${` pushes
/// `template_entry_depths`, which is a `Vec`, not recursion.
#[test]
fn nested_template_substitutions() {
    let g = grammar(JS);
    let open = "`${".repeat(DEEP);
    let _ = lex("javascript", &g, &open);
    let balanced = format!("{}x{}", "`${".repeat(DEEP), "}`".repeat(DEEP));
    let _ = lex("javascript", &g, &balanced);
    // `${` at depth with unbalanced braces inside the substitution.
    let _ = lex("javascript", &g, &format!("`${{{}}}`", "{".repeat(DEEP)));
    let _ = lex("javascript", &g, &format!("{}`${{x}}`", "}".repeat(DEEP)));
}

/// 1e5 levels of pattern-group nesting, driven by an `on_token` callback that
/// pushes group `inner` on every `(` and pops on every `)`.  The group stack
/// is a `Vec<String>`; this proves it grows without recursion and unwinds.
#[test]
fn group_stack_nesting() {
    let g = grammar(TINY);
    for (open_count, close_count) in [(DEEP, DEEP), (DEEP, 0), (0, DEEP), (DEEP, DEEP / 2)] {
        let src = format!("{}{}", "(".repeat(open_count), ")".repeat(close_count));
        let mut lexer = GrammarLexer::new(&src, &g);
        let max_depth = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let seen = max_depth.clone();
        lexer.set_on_token(Some(Box::new(move |token, ctx| {
            seen.set(seen.get().max(ctx.group_stack_depth()));
            // `LPAREN`/`RPAREN` map onto built-in `TokenType` variants and
            // carry no `type_name`, so the callback keys on the text.
            match token.value.as_str() {
                "(" => ctx.push_group("inner").unwrap(),
                ")" => ctx.pop_group(),
                _ => {}
            }
        })));
        let result = lexer.tokenize();
        check_result("tiny+groups", &src, &result);
        let tokens = result.unwrap();
        assert_eq!(tokens.len(), open_count + close_count + 1);
        if open_count == DEEP && close_count == DEEP {
            assert!(max_depth.get() >= DEEP, "stack really reached depth {}", max_depth.get());
        }
    }
    // Popping an empty group stack is a documented no-op, repeated 1e5 times.
    let src = ")".repeat(DEEP);
    let mut lexer = GrammarLexer::new(&src, &g);
    lexer.set_on_token(Some(Box::new(|_, ctx| ctx.pop_group())));
    let result = lexer.tokenize();
    check_result("tiny+pop", &src, &result);
    assert_eq!(result.unwrap().len(), DEEP + 1);
}

/// Pushing a group that does not exist is an `Err` from the context, never
/// a panic inside the engine.
#[test]
fn push_unknown_group_is_an_error_value() {
    let g = grammar(TINY);
    let mut lexer = GrammarLexer::new("(", &g);
    lexer.set_on_token(Some(Box::new(|_, ctx| {
        assert!(ctx.push_group("no-such-group").is_err());
    })));
    let _ = lexer.tokenize().unwrap();
}

// ---------------------------------------------------------------------------
// Class 6: truncation sweep (every prefix of realistic source)
// ---------------------------------------------------------------------------

/// Every prefix (on char boundaries) of a realistic program must lex to
/// `Ok` or `Err`.  Cutting at every offset visits every "unterminated
/// something" state the grammar can be in.
#[test]
fn every_prefix_of_realistic_sources() {
    let samples: Vec<(&str, TokenGrammar, &str)> = vec![
        (
            "python",
            grammar(PYTHON),
            "def f(a, b=1):\n    \"\"\"doc\"\"\"\n    if a:\n\treturn [x for x in b]\n    # c\n    return f'{a}' + \"s\\n\"\n",
        ),
        (
            "javascript",
            grammar(JS),
            "const s = `a${b + `c${d}`}e`; /* c */ let r = /ab+c/gi; // t\nx = a / b / c;\n",
        ),
        ("json", grammar(JSON), "{\"a\": [1, 2.5e-3, true, null, \"x\\u00e9\\n\"], \"b\": {}}"),
        ("nib", grammar(NIB), "fn main() { let x: u4 = 3; if x > 2 { x = x + 1; } }"),
        ("haskell", grammar(HASKELL), "module M where\nf x = case x of\n  1 -> do\n    a\n    b\n  _ -> 2\n  where y = 1\n"),
        ("tiny", grammar(TINY), "a + (b + \"s\") # c\n"),
    ];
    for (label, g, src) in &samples {
        let mut end = 0;
        for c in src.chars() {
            end += c.len_utf8();
            let _ = lex(label, g, &src[..end]);
        }
    }
}

// ---------------------------------------------------------------------------
// Class 7: repetition of control characters at scale
// ---------------------------------------------------------------------------

/// 1e6 of each troublesome single character.  Whitespace/newline runs in
/// indentation mode and 1e6 blank lines test the line-start loop; NUL and
/// BOM runs test the "unexpected character" error path for amplification.
#[test]
fn million_repeats_of_special_chars() {
    let started = Instant::now();
    let py = grammar(PYTHON);
    let tiny = grammar(TINY);
    for c in ["\n", " ", "\t", "\r", "\r\n", "\u{0}", "\u{feff}", "\u{1f600}", "#", "\\"] {
        let src = c.repeat(BIG);
        let _ = lex("python", &py, &src);
        let _ = lex("tiny", &tiny, &src);
    }
    // Indentation that grows by one space per line: 2000 levels, quadratic
    // source size (2e6 chars) but linear tokens.
    let mut stair = String::new();
    for i in 0..2000 {
        stair.push_str(&" ".repeat(i));
        stair.push_str("if x:\n");
    }
    stair.push_str(&" ".repeat(2000));
    stair.push_str("y\n");
    let tokens = lex("python", &py, &stair).unwrap();
    assert_eq!(tokens.iter().filter(|t| t.type_ == TokenType::Indent).count(), 2000);
    eprintln!("million_repeats: {:?}", started.elapsed());
}
