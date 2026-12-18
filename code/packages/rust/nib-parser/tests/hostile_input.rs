//! Hostile-input sweep for the Nib lexer + parser (issue #21873, slice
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
//! `parse_nib` runs the lexer first (a lexical error becomes a
//! `GrammarParseError`), so this file covers both `nib-lexer` and
//! `nib-parser` through the parser's public entry point; `nib-lexer` also has
//! its own direct sweep.  The positive fixtures are valid Nib programs
//! (hand-copied from the crate's unit tests and the `lang-aot` Nib conformance
//! corpus); the generators in `hostile-input-mutations` turn them into hostile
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

use coding_adventures_nib_lexer::try_tokenize_nib;
use coding_adventures_nib_parser::parse_nib;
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

/// Valid Nib programs: one per statement/expression family.
const FIXTURES: &[&str] = &[
    "fn main() { let x: u4 = 1; }",
    "fn main() { let x: u4 = 1 +% 2; }",
    "fn main() { let x: u8 = 1 << 2 >> 1; }",
    "fn main() { let x: u4 = (1 +? 2); return x; }",
    "static r0: u8 = 0;\nconst K: u4 = 3;\nfn add(a: u4, b: u4) -> u4 { return a +% b; }\nfn main() -> u8 { r0 = add(1, 2); return 0; }",
    "fn main() { for i: u8 in 0..8 { let y: u8 = i & 1 | 2 ^ 3; } while 1 < 2 { } if 1 == 1 && !(2 != 3) { } else { } }",
    "fn main() { let b: bool = ~1 >= 2 || 3 <= 4; let z: bcd = 9 - 1 * 2 / 1 % 3; }",
    "static r0: u4 = 0;\nstatic r1: u4 = 0;\nfn main() -> u8 {\n    let x1: u4 = 0; let y1: u4 = 0; r0 = x1 +? y1;\n    let x2: u4 = 0; let y2: u4 = 1; r1 = x2 +? y2;\n    for i: u8 in 0..255 { r0 = r0 + 1; }\n    return 0;\n}\n",
];

/// Hostile characters spliced into the program: stray symbols, NUL, CRLF,
/// non-ASCII, and a lone unterminated token start.
const HOSTILE_SNIPPETS: &[&str] = &[
    "", "$", "@", "#", "\0", "\r\n", "\u{e9}", "\u{1F600}", "\u{feff}", "0x", "0b", "0xZZ", "\"",
    "'", "..", "+%", "+?", "->", "fn", "}", ")", "{", "(",
];

fn sweep(src: &str) {
    let _ = parse_nib(src);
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
    let tokens = try_tokenize_nib(src).expect("positive fixture must lex");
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
    let err = on_small_stack(move || parse_nib(&src).err());
    let err = err.unwrap_or_else(|| panic!("{what}: 1e5-deep input must not parse"));
    assert!(err.is_depth_exceeded(), "{what}: expected depth-exceeded, got {err}");
}

#[test]
fn fixtures_are_actually_valid() {
    for src in FIXTURES {
        parse_nib(src).unwrap_or_else(|e| panic!("fixture must parse: {src:?}: {e}"));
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
    let src = nest_in("fn main() { let x: u4 = ", "(", ")", DEEP, "1", "; }");
    assert_depth_refused(src, "parentheses");
}

#[test]
fn deep_call_nesting_is_refused() {
    let src = nest_in("fn main() { let x: u4 = ", "f(", ")", DEEP, "1", "; }");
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
        let src = nest_in("fn main() { let x: u4 = ", op, "", DEEP, "1", "; }");
        assert_depth_refused(src, "unary operator");
    }
}

#[test]
fn unterminated_deep_nesting_is_refused() {
    let src = nest_in("fn main() { let x: u4 = ", "(", "", UNTERMINATED_DEEP, "1", "");
    assert_depth_refused(src, "unterminated parentheses");
}

/// A flat `a op a op a ...` chain parses as N *sibling* children at constant
/// rule depth, so the depth guard never fires; the risk is a recursive or
/// quadratic fold.  Ok or Err is fine, a crash is not.  Two operators from
/// different precedence layers keep the (1e5-token) cost bounded; they are
/// separate tests so the harness runs them in parallel.
fn flat_chain(op: &str) {
    let chain = operator_chain("1", op, DEEP);
    let src = format!("fn main() {{ let x: u4 = {chain}; }}");
    on_small_stack(move || sweep(&src));
}

#[test]
fn flat_additive_chain_does_not_crash() {
    flat_chain("+%");
}

#[test]
fn flat_logical_chain_does_not_crash() {
    flat_chain("&&");
}
