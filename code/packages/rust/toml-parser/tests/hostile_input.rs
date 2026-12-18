//! Hostile-input sweep for the TOML parser (through `try_parse_toml`) (issue #21902, slice LP-4b of the
//! lexer/parser hostile-input epic #21869; harness from slice LP-4a, #21873).
//!
//! # Contract under test
//!
//! > any input yields `Ok` or `Err`; never a panic, never a stack overflow,
//! > never a super-linear blow-up.
//!
//! A panic fails a test on its own (no `catch_unwind`) and a stack overflow
//! aborts the whole test binary, so *returning* is the proof.  No wall-clock
//! bound is asserted: a debug build cannot separate linear from quadratic work
//! in absolute terms.  The only timing check is a *ratio* test (best of 5 at
//! `n` against best of 5 at `8n`, ratio below 32): a linear algorithm lands
//! near 8, a quadratic one near 64.
//!
//! # What is exercised, and why each mutation matters
//!
//! The positive fixtures are valid TOML snippets (modelled on the crate's
//! unit tests).  `hostile-input-mutations` turns them into hostile ones:
//!
//! | class                          | generator                        | what it catches                                   |
//! |--------------------------------|----------------------------------|---------------------------------------------------|
//! | truncation at every prefix     | `prefixes` (stride if long)      | "file ended here": EOF in the middle of any rule  |
//! | a missing token                | `delete_each`                    | a rule that assumes its next token is present     |
//! | a repeated token               | `duplicate_each`                 | doubled delimiters / operators / keywords         |
//! | stray bytes at every boundary  | splice of `HOSTILE_SNIPPETS`     | bytes the lexer has no rule for (NUL, `$`, emoji) |
//! | an unterminated delimiter      | `unterminated_variants`          | a quote / bracket that never closes               |
//! | 1e5-deep bracket nesting       | `nest_in`                        | native stack overflow in a recursive descent      |
//! | 1e5-wide flat chain            | `operator_chain`                 | quadratic or recursive folding of a long sibling run |
//!
//! Fixtures of at most [`FULL_SWEEP_CHARS`] chars are truncated at *every* char
//! boundary; longer ones at a stride giving about [`MAX_PREFIXES`] cuts (the
//! empty and the whole input are always included).
//!
//! Deep cases run on a spawned thread with an explicit 2 MiB stack (the Rust
//! default for a spawned thread), so a guard that trips too late shows up here
//! as an abort rather than being hidden by the test harness's bigger stack.

use coding_adventures_toml_lexer::create_toml_lexer;
use coding_adventures_toml_parser::try_parse_toml;
use hostile_input_mutations::{
    delete_each, duplicate_each, locate_spans, nest_in, operator_chain, prefixes,
    unterminated_variants,
};

const FULL_SWEEP_CHARS: usize = 400;
const MAX_PREFIXES: usize = 200;
const DEEP: usize = 100_000;
/// Size of the second and later flat chains (the first uses `DEEP`): they
/// exercise other grammar productions, and a debug build parses ~1e5 tokens slowly.
const MID_CHAIN: usize = 20_000;
/// The unterminated-nesting variant is a cheaper extra (still far past any cap).
const UNTERMINATED_DEEP: usize = 10_000;
const STACK: usize = 2 * 1024 * 1024;
/// Flat-chain sizes for the ratio test: `RATIO_N` against `8 * RATIO_N`.
const RATIO_N: usize = 1000;
/// Number of parallel splice tests (see `splice_lane`).
const SPLICE_LANES: usize = 4;

fn stride_for(src: &str) -> usize {
    let chars = src.chars().count();
    if chars <= FULL_SWEEP_CHARS {
        1
    } else {
        chars / MAX_PREFIXES
    }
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

/// Every char boundary of `src` (byte offsets), including the very end.
fn char_boundaries(src: &str) -> Vec<usize> {
    let mut v: Vec<usize> = src.char_indices().map(|(i, _)| i).collect();
    v.push(src.len());
    v
}

/// Best (minimum) of five timings of `f` on `src`: the minimum discards
/// scheduler noise, which only ever adds time.
fn best_of_5(src: &str, f: fn(&str)) -> std::time::Duration {
    (0..5)
        .map(|_| {
            let start = std::time::Instant::now();
            f(src);
            start.elapsed()
        })
        .min()
        .expect("five samples")
}

/// Work for `8n` must be less than 32x the work for `n` (linear is about 8x,
/// quadratic about 64x).  A ratio, never an absolute bound.
fn assert_scales_linearly(make: impl Fn(usize) -> String, f: fn(&str), what: &str) {
    let small = best_of_5(&make(RATIO_N), f).as_secs_f64().max(1e-9);
    let big = best_of_5(&make(8 * RATIO_N), f).as_secs_f64();
    let ratio = big / small;
    assert!(
        ratio < 32.0,
        "{what}: 8x input took {ratio:.1}x as long (limit 32x)"
    );
}

/// Splice every `SPLICE_LANES`th snippet (starting at `lane`) at every char
/// boundary of `src`.  Lane 0 also tries each snippet on its own.  Splitting
/// the cross product into lanes lets the test harness run them in parallel:
/// each lex/parse builds its grammar from scratch, which is slow in debug.
fn splice_lane(src: &str, lane: usize, mut f: impl FnMut(&str)) {
    for at in char_boundaries(src) {
        for snippet in HOSTILE_SNIPPETS.iter().skip(lane).step_by(SPLICE_LANES) {
            let mut m = String::from(&src[..at]);
            m.push_str(snippet);
            m.push_str(&src[at..]);
            f(&m);
        }
    }
    for snippet in HOSTILE_SNIPPETS.iter().skip(lane).step_by(SPLICE_LANES) {
        f(snippet);
    }
}

/// Valid fixtures, one per construct family.
const FIXTURES: &[&str] = &[
    "title = \"T\"",
    "[s]\nh = \"x\"\np = 8\n",
    "[[p]]\nn = \"H\"\n",
    "a.b = 1\np = { x = 1 }\n",
    "c = [\n \"r\",\n]\nok = true\n",
    "d = 1979-05-27T07:32:00Z\n",
    "s = \"\"\"l\nm\"\"\"\nh = 0xFF\n",
    "a = [[1], [2]]\n",
];

/// Fixture used for the splice-at-every-boundary test (kept short: it costs
/// `chars x snippets` runs).
const SPLICE_FIXTURE: &str = "a = [1]\n[t]\n";

/// Hostile bytes and half-formed tokens: NUL, CRLF, a stray `$`, quotes, an
/// emoji, a BOM, an ESC control, a backslash, lone delimiters, plus
/// language-specific openers that never close.
const HOSTILE_SNIPPETS: &[&str] = &[
    "",
    "$",
    "@",
    "#",
    "\0",
    "\r\n",
    "\u{e9}",
    "\u{1f600}",
    "\u{feff}",
    "\u{1b}",
    "\"",
    "'",
    "\\",
    "&",
    "{",
    "}",
    "(",
    ")",
    "[",
    "]",
    "<",
    "/*",
    ";",
    "\"\"\"",
    "'''",
    "[[",
];

/// Parse `src`, mapping the error to its message.  Only `Ok`/`Err` matters.
fn parse(src: &str) -> Result<(), String> {
    try_parse_toml(src).map(|_| ()).map_err(|e| e.to_string())
}

fn sweep(src: &str) {
    let _ = parse(src);
}

/// Token texts of a valid fixture, via the language's own lexer.
fn token_spans(src: &str) -> Vec<std::ops::Range<usize>> {
    let values: Vec<String> = create_toml_lexer(src)
        .tokenize()
        .expect("positive fixture must lex")
        .into_iter()
        .map(|t| t.value)
        .collect();
    let refs: Vec<&str> = values.iter().map(String::as_str).collect();
    locate_spans(src, &refs)
}

#[allow(dead_code)] // not every language exercises every expectation
/// What a deep input must produce.  This crate's error type does not carry the
/// depth-guard message (`TomlParseError::Syntax` covers every syntax failure),
/// so the strongest checkable statement is "an error, not a crash".
#[derive(Clone, Copy)]
enum Expect {
    DepthRefused,
    AnyErr,
    Anything,
}

fn assert_refused(src: String, what: &'static str, expect: Expect) {
    let outcome = on_small_stack(move || parse(&src));
    match expect {
        Expect::DepthRefused | Expect::AnyErr => {
            assert!(
                outcome.is_err(),
                "{what}: deep input must be refused with Err"
            );
        }
        Expect::Anything => {}
    }
}

#[test]
fn fixtures_are_actually_valid() {
    for src in FIXTURES {
        parse(src).unwrap_or_else(|e| panic!("fixture must parse: {src:?}: {e}"));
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
fn unterminated_delimiters() {
    for src in FIXTURES {
        for m in unterminated_variants(src, UNTERMINATED_PAIRS) {
            sweep(&m);
        }
    }
}

#[test]
fn hostile_snippets_spliced_at_every_char_boundary_lane_0() {
    splice_lane(SPLICE_FIXTURE, 0, sweep);
}

#[test]
fn hostile_snippets_spliced_at_every_char_boundary_lane_1() {
    splice_lane(SPLICE_FIXTURE, 1, sweep);
}

#[test]
fn hostile_snippets_spliced_at_every_char_boundary_lane_2() {
    splice_lane(SPLICE_FIXTURE, 2, sweep);
}

#[test]
fn hostile_snippets_spliced_at_every_char_boundary_lane_3() {
    splice_lane(SPLICE_FIXTURE, 3, sweep);
}

/// Delimiter pairs whose closer is dropped in turn.
const UNTERMINATED_PAIRS: &[(char, char)] = &[('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\'')];

/// 1e5 nested arrays `a = [[[...]]]`.
#[test]
fn deep_array_nesting() {
    let src = nest_in("a = ", "[", "]", DEEP, "1", "\n");
    assert_refused(src, "deep_array_nesting", Expect::DepthRefused);
}

/// 1e5 nested inline tables `a = {a={a=...}}`.
#[test]
fn deep_inline_table_nesting() {
    let src = nest_in("a = ", "{a=", "}", DEEP, "1", "\n");
    assert_refused(src, "deep_inline_table_nesting", Expect::DepthRefused);
}

/// 1e5 arrays of inline tables.
#[test]
fn deep_mixed_nesting() {
    let src = nest_in("a = ", "[{a=", "}]", DEEP, "1", "\n");
    assert_refused(src, "deep_mixed_nesting", Expect::DepthRefused);
}

/// A flat array of 1e5 elements.
#[test]
fn flat_array_chain() {
    let build = |n: usize| ["a = [", operator_chain("1", ",", n).as_str(), "]\n"].concat();
    let src = build(DEEP);
    on_small_stack(move || sweep(&src));
    assert_scales_linearly(build, sweep, "flat_array_chain");
}

/// A 1e5-segment dotted key `a.a.a. ... = 1`.  (20k rather than 1e5: the first chain already proves the 1e5 case; this one proves the production.)
#[test]
fn flat_dotted_key_chain() {
    let build = |n: usize| ["", operator_chain("a", ".", n).as_str(), " = 1\n"].concat();
    let src = build(MID_CHAIN);
    on_small_stack(move || sweep(&src));
    assert_scales_linearly(build, sweep, "flat_dotted_key_chain");
}

/// 1e5 sibling `a = 1` lines (a document with 1e5 key/values).  (20k rather than 1e5: the first chain already proves the 1e5 case; this one proves the production.)
#[test]
fn flat_key_value_chain() {
    let build = |n: usize| ["", operator_chain("a = 1", "\n", n).as_str(), "\n"].concat();
    let src = build(MID_CHAIN);
    on_small_stack(move || sweep(&src));
    assert_scales_linearly(build, sweep, "flat_key_value_chain");
}

/// Unterminated deep nesting: the closers never arrive, so a recursive
/// descent has to bail at its cap (or at EOF) rather than recurse 1e4 deep.
#[test]
fn unterminated_deep_arrays() {
    let src = nest_in("a = ", "[", "", UNTERMINATED_DEEP, "1", "\n");
    assert_refused(src, "unterminated_deep_arrays", Expect::DepthRefused);
}
#[test]
fn unterminated_deep_inline_tables() {
    let src = nest_in("a = ", "{a=", "", UNTERMINATED_DEEP, "1", "\n");
    assert_refused(src, "unterminated_deep_inline_tables", Expect::DepthRefused);
}
