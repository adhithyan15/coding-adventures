//! Hostile-input sweep for the Oct lexer + parser (issue #21873, slice
//! LP-4a of the lexer/parser hostile-input epic #21869).
//!
//! # Contract under test
//!
//! > any input yields `Ok` or `Err`; never a panic, never a stack overflow.
//!
//! A panic fails a test on its own (no `catch_unwind`), and a stack overflow
//! aborts the whole test binary, so *returning* is the proof.  Nothing here
//! asserts a wall-clock bound: a debug build cannot separate linear from
//! quadratic work; the 1e5-sized inputs are big enough that a super-linear
//! or recursive algorithm could not finish at all.
//!
//! # What is exercised
//!
//! `parse_oct` runs the lexer first (a lexical error becomes a
//! `GrammarParseError`, after the fix described in the crate CHANGELOG), so this file covers both `oct-lexer` and
//! `oct-parser` through the parser's public entry point; `oct-lexer` also has
//! its own direct sweep.  The positive fixtures are valid Oct programs
//! (hand-copied from the crate's unit tests); the generators in `hostile-input-mutations` turn them into hostile
//! ones:
//!
//! | class                         | generator                                  |
//! |-------------------------------|--------------------------------------------|
//! | truncation at every prefix    | `prefixes` (stride for long fixtures)      |
//! | a missing token               | `delete_each`                              |
//! | a repeated token              | `duplicate_each`                           |
//! | a closing bracket that is gone| `unterminated_variants`                    |
//! | 1e5-deep nesting              | `nest_in` for `(`, call `f(`, `{`, unary   |
//! | 1e5-wide flat operator chain  | `operator_chain`                           |
//!
//! # Sampling
//!
//! Fixtures of at most [`FULL_SWEEP_CHARS`] chars are truncated at *every*
//! char boundary; longer ones at a stride giving about [`MAX_PREFIXES`] cuts
//! (the empty and the whole input are always included).
//!
//! # Deep inputs
//!
//! Deep cases run on a spawned thread with an explicit 2 MiB stack (the
//! default for a Rust thread), so a guard that trips too late shows up as an
//! abort here rather than being hidden by the test harness's bigger stack.
//! Nested input must be refused with the parser's depth-exceeded signal.

use coding_adventures_oct_lexer::create_oct_lexer;
use coding_adventures_oct_parser::parse_oct;
use hostile_input_mutations::{
    delete_each, duplicate_each, locate_spans, nest_in, operator_chain, prefixes,
    unterminated_variants,
};

const FULL_SWEEP_CHARS: usize = 400;
const MAX_PREFIXES: usize = 200;
const DEEP: usize = 100_000;
/// The unterminated-nesting variant is a cheaper extra (still far past any cap).
const UNTERMINATED_DEEP: usize = 10_000;
const STACK: usize = 2 * 1024 * 1024;

/// Valid Oct programs: one per statement/expression family.
const FIXTURES: &[&str] = &[
    "fn main() { }",
    "fn main() { let x: u8 = 5; }",
    "fn add(a: u8, b: u8) -> u8 { return a + b; }",
    "fn t() { if 1 == 1 { } else { } }",
    "fn t() { while 1 == 1 { } loop { break; } }",
    "fn t() { out(1, 0); let v: u8 = in(2); }",
    "fn forty_two() -> u8 { return 42; } fn main() { let r: u8 = forty_two(); }",
    "static counter: u8 = 0;\nfn main() { }",
    "fn t() { if 1 + 2 == 3 && !(4 != 5) || ~6 >= 7 { let b: bool = 1 < 2; } }",
    "static a: u8 = 0;\nstatic b: u8 = 1;\nfn bump(x: u8, y: u8) -> u8 {\n    let s: u8 = x + y & 255 | 1 ^ 2;\n    a = s;\n    while s > 0 { s = s - 1; if s == 3 { break; } }\n    return a;\n}\nfn main() { let r: u8 = bump(1, 2); out(1, r); return; }\n",
];

/// Hostile characters spliced into the program: stray symbols, NUL, CRLF,
/// non-ASCII, and a lone unterminated token start.
const HOSTILE_SNIPPETS: &[&str] = &[
    "", "$", "@", "#", "\0", "\r\n", "\u{e9}", "\u{1F600}", "\u{feff}", "0x", "0b", "0xZZ", "\"",
    "'", "..", "->", "fn", "}", ")", "{", "(",
];

fn sweep(src: &str) {
    let _ = parse_oct(src);
}

fn stride_for(src: &str) -> usize {
    let chars = src.chars().count();
    if chars <= FULL_SWEEP_CHARS {
        1
    } else {
        chars / MAX_PREFIXES
    }
}

/// Token texts of a fixture, via the lexer (valid fixtures always lex).
fn token_spans(src: &str) -> Vec<std::ops::Range<usize>> {
    let tokens = create_oct_lexer(src)
        .tokenize()
        .expect("positive fixture must lex");
    let values: Vec<&str> = tokens.iter().map(|t| t.value.as_str()).collect();
    locate_spans(src, &values)
}

/// Run `f` on a thread with an explicit 2 MiB stack; a stack overflow aborts
/// the process, any panic inside is surfaced by `join`.
fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(f)
        .expect("spawn")
        .join()
        .expect("hostile input must not panic")
}

/// Deep input must come back as an `Err` that reports depth exhaustion.
fn assert_depth_refused(src: String, what: &'static str) {
    let err = on_small_stack(move || parse_oct(&src).err());
    let err = err.unwrap_or_else(|| panic!("{what}: 1e5-deep input must not parse"));
    assert!(err.is_depth_exceeded(), "{what}: expected depth-exceeded, got {err}");
}

#[test]
fn fixtures_are_actually_valid() {
    for src in FIXTURES {
        parse_oct(src).unwrap_or_else(|e| panic!("fixture must parse: {src:?}: {e}"));
    }
}

#[test]
fn truncation_at_every_prefix() {
    for src in FIXTURES {
        for prefix in prefixes(src, stride_for(src)) {
            sweep(prefix);
        }
    }
}

#[test]
fn delete_and_duplicate_each_token() {
    for src in FIXTURES {
        let spans = token_spans(src);
        assert!(!spans.is_empty());
        for m in delete_each(src, &spans).chain(duplicate_each(src, &spans)) {
            sweep(&m);
        }
    }
}

#[test]
fn unterminated_brackets() {
    for src in FIXTURES {
        for m in unterminated_variants(src, &[('(', ')'), ('{', '}')]) {
            sweep(&m);
        }
    }
}

#[test]
fn hostile_snippets_spliced_at_every_token_boundary() {
    let src = FIXTURES[0];
    for span in token_spans(src) {
        for snippet in HOSTILE_SNIPPETS {
            let mut m = String::from(&src[..span.start]);
            m.push_str(snippet);
            m.push_str(&src[span.start..]);
            sweep(&m);
        }
    }
    for snippet in HOSTILE_SNIPPETS {
        sweep(snippet);
    }
}

#[test]
fn deep_parenthesis_nesting_is_refused() {
    let src = nest_in("fn main() { let x: u8 = ", "(", ")", DEEP, "1", "; }");
    assert_depth_refused(src, "parentheses");
}

#[test]
fn deep_call_nesting_is_refused() {
    let src = nest_in("fn main() { let x: u8 = ", "f(", ")", DEEP, "1", "; }");
    assert_depth_refused(src, "call parentheses");
}

#[test]
fn deep_block_nesting_is_refused() {
    let src = nest_in("fn main() { ", "if 1 {", "}", DEEP, "", " }");
    assert_depth_refused(src, "braces");
}

#[test]
fn deep_unary_nesting_is_refused() {
    for op in ["!", "~"] {
        let src = nest_in("fn main() { let x: u8 = ", op, "", DEEP, "1", "; }");
        assert_depth_refused(src, "unary operator");
    }
}

#[test]
fn unterminated_deep_nesting_is_refused() {
    let src = nest_in("fn main() { let x: u8 = ", "(", "", UNTERMINATED_DEEP, "1", "");
    assert_depth_refused(src, "unterminated parentheses");
}

/// A flat `a op a op a ...` chain parses as N *sibling* children at constant
/// rule depth, so the depth guard never fires; the risk is a recursive or
/// quadratic fold.  Ok or Err is fine, a crash is not.  Two operators from
/// different precedence layers keep the (1e5-token) cost bounded; they are
/// separate tests so the harness runs them in parallel.
fn flat_chain(op: &str) {
    let chain = operator_chain("1", op, DEEP);
    let src = format!("fn main() {{ let x: u8 = {chain}; }}");
    on_small_stack(move || sweep(&src));
}

#[test]
fn flat_additive_chain_does_not_crash() {
    flat_chain("+");
}

#[test]
fn flat_logical_chain_does_not_crash() {
    flat_chain("&&");
}

// ---------------------------------------------------------------------------
// `try_create_oct_parser` (issue #21901): the fallible twin of the panicking
// `create_oct_parser`.  Every hostile variant must come back as `Ok`/`Err`;
// when the parser is built it must also run to an `Ok`/`Err` without panic.
// ---------------------------------------------------------------------------

fn try_create_sweep(src: &str) {
    if let Ok(mut parser) = coding_adventures_oct_parser::try_create_oct_parser(src) {
        let _ = parser.parse();
    }
}

#[test]
fn try_create_oct_parser_never_panics_on_hostile_text() {
    for src in FIXTURES {
        for p in prefixes(src, stride_for(src)) {
            try_create_sweep(p);
        }
        for v in unterminated_variants(src, &[('(', ')'), ('{', '}')]) {
            try_create_sweep(&v);
        }
        for (i, _) in src.char_indices() {
            for h in ["$", "\0"] {
                try_create_sweep(&format!("{}{}{}", &src[..i], h, &src[i..]));
            }
        }
    }
}

#[test]
fn try_create_oct_parser_reports_lexical_error() {
    let err = coding_adventures_oct_parser::try_create_oct_parser("fn main() { $ }")
        .err()
        .expect("stray `$` is a lexical error");
    assert_eq!((err.line, err.column), (1, 13));
    assert!(coding_adventures_oct_parser::try_create_oct_parser("fn main() { }").is_ok());
}
