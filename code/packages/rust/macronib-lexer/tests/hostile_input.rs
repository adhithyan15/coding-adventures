//! Hostile-input sweep for the MacroNib lexer (issue #21873, slice LP-4a of the
//! lexer/parser hostile-input epic #21869).
//!
//! # Contract under test
//!
//! > any input yields `Ok` or `Err`; never a panic, never a stack overflow.
//!
//! A panic fails a test on its own (no `catch_unwind`) and a stack overflow
//! aborts the whole test binary, so *returning* is the proof.  No wall-clock
//! bound is asserted: a debug build cannot separate linear from quadratic
//! work; the 1e5-sized inputs are big enough that a super-linear algorithm
//! could not finish.
//!
//! # Scope: lexer only
//!
//! MacroNib has no parser crate (its preprocessed stream is parsed by
//! `nib-parser`), so the lexer is exercised directly.  A lexer has no recursion and therefore no
//! `is_depth_exceeded()` signal; the deep cases here prove that 1e5-deep
//! bracket runs and a 1e5-long operator chain *lex* (`Ok`) without a stack
//! overflow, on a thread with an explicit 2 MiB stack.
//!
//! # What is exercised
//!
//! The positive fixtures below are valid MacroNib programs (modelled on the
//! crate's unit tests and the language's examples).  The generators in
//! `hostile-input-mutations` turn them into hostile inputs:
//!
//! | class                          | generator                               |
//! |--------------------------------|-----------------------------------------|
//! | truncation at every prefix     | `prefixes` (stride for long fixtures)   |
//! | a missing / repeated token     | `delete_each` / `duplicate_each`        |
//! | an unterminated delimiter      | `unterminated_variants`                 |
//! | stray / NUL / non-ASCII bytes  | spliced at every token boundary         |
//! | 1e5-deep brackets, 1e5 chain   | `nest_in`, `operator_chain`             |
//!
//! Fixtures of at most [`FULL_SWEEP_CHARS`] chars are truncated at *every*
//! char boundary; longer ones at a stride giving about [`MAX_PREFIXES`] cuts.

use coding_adventures_macronib_lexer::try_tokenize_macronib;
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

/// Valid MacroNib programs: one per token family.
const FIXTURES: &[&str] = &[
    "fn main() { let x: u4 = 1; }",
    "fn main() { let x: u4 = 1 +% 2; }",
    "fn main() { let x: u8 = 1 << 2 >> 1; }",
    "static r0: u8 = 0;\nconst K: u4 = 3;\nfn add(a: u4, b: u4) -> u4 { return a +% b; }\nfn main() -> u8 { r0 = add(1, 2); return 0; }",
    "fn main() { for i: u8 in 0..8 { let y: u8 = i & 1 | 2 ^ 3; } while 1 < 2 { } if 1 == 1 && !(2 != 3) { } else { } }",
    "fn main() { let b: bool = ~1 >= 2 || 3 <= 4; let z: bcd = 9 - 1 * 2 / 1 % 3 +? 0x1F; let w: u4 = 0b101; }",
    ".include \"helper.nib\"\n.set N 3\n.ifdef N\nfn main() { let x: u4 = 1; }\n.else\nfn main() { }\n.endif\n",
    ".ifdef A\n.ifdef B\nfn f() { }\n.endif\n.endif\n.include \"a.nib\"\n",
];

/// Hostile characters spliced into the program: stray symbols, NUL, CRLF,
/// non-ASCII, and half-formed tokens.
const HOSTILE_SNIPPETS: &[&str] = &[
    "", "$", "@", "#", "\0", "\r\n", "\u{e9}", "\u{1F600}", "\u{feff}", "0x", "0b", "0xZZ",
    "\"", "'", "..", "->", "fn", "}", ")", "{", "(", ".", ".include", "@include", "@end",
];

/// The token texts of `src`, or the lexer's error message.
fn lex(src: &str) -> Result<Vec<String>, String> {
    try_tokenize_macronib(src).map(|tokens| tokens.into_iter().map(|t| t.value).collect())
}

fn stride_for(src: &str) -> usize {
    let chars = src.chars().count();
    if chars <= FULL_SWEEP_CHARS {
        1
    } else {
        chars / MAX_PREFIXES
    }
}

fn token_spans(src: &str) -> Vec<std::ops::Range<usize>> {
    let values = lex(src).expect("positive fixture must lex");
    let refs: Vec<&str> = values.iter().map(String::as_str).collect();
    locate_spans(src, &refs)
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

#[test]
fn fixtures_are_actually_valid() {
    for src in FIXTURES {
        lex(src).unwrap_or_else(|e| panic!("fixture must lex: {src:?}: {e}"));
    }
}

#[test]
fn truncation_at_every_prefix() {
    for src in FIXTURES {
        for prefix in prefixes(src, stride_for(src)) {
            let _ = lex(prefix);
        }
    }
}

#[test]
fn delete_and_duplicate_each_token() {
    for src in FIXTURES {
        let spans = token_spans(src);
        assert!(!spans.is_empty());
        for m in delete_each(src, &spans).chain(duplicate_each(src, &spans)) {
            let _ = lex(&m);
        }
    }
}

#[test]
fn unterminated_delimiters() {
    for src in FIXTURES {
        for m in unterminated_variants(src, &[('(', ')'), ('{', '}'), ('"', '"')]) {
            let _ = lex(&m);
        }
    }
}

#[test]
fn hostile_snippets_spliced_at_every_token_boundary() {
    let src = FIXTURES[FIXTURES.len() - 1];
    for span in token_spans(src) {
        for snippet in HOSTILE_SNIPPETS {
            let mut m = String::from(&src[..span.start]);
            m.push_str(snippet);
            m.push_str(&src[span.start..]);
            let _ = lex(&m);
        }
    }
    for snippet in HOSTILE_SNIPPETS {
        let _ = lex(snippet);
    }
}

#[test]
fn deep_parentheses_lex() {
    let src = nest_in("fn main() { let x: u4 = ", "(", ")", DEEP, "1", "; }");
    assert!(on_small_stack(move || lex(&src)).is_ok());
}

#[test]
fn deep_braces_lex() {
    let src = nest_in("fn main() ", "{", "}", DEEP, "", "");
    assert!(on_small_stack(move || lex(&src)).is_ok());
}

#[test]
fn unterminated_deep_nesting_lexes() {
    let src = nest_in("fn main() { let x: u4 = ", "(", "", UNTERMINATED_DEEP, "1", "");
    assert!(on_small_stack(move || lex(&src)).is_ok());
}

#[test]
fn flat_operator_chain_lexes() {
    let chain = operator_chain("1", "+%", DEEP);
    let src = ["fn main() { let x: u4 = ", chain.as_str(), "; }"].concat();
    assert!(on_small_stack(move || lex(&src)).is_ok());
}

#[test]
fn unterminated_string_runs_to_end_of_input() {
    for src in [
        ".include \"never closed",
        ".include \"never closed\nfn main() { }",
        "\"",
        "\"\"\"",
        ".include \"a\" \"b",
    ] {
        let _ = lex(src);
    }
    // A 1e5-char unterminated string body.
    let long = format!(".include \"{}", "x".repeat(DEEP));
    assert!(on_small_stack(move || lex(&long)).is_err());
}
