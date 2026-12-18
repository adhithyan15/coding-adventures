//! Hostile-input sweep for the SQL parser (through `parse_sql`) (issue #21902, slice LP-4b of the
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
//! The positive fixtures are valid SQL snippets (modelled on the crate's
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

use coding_adventures_sql_lexer::create_sql_lexer;
use coding_adventures_sql_parser::parse_sql;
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
    "SELECT * FROM users",
    "SELECT id FROM t WHERE age > 18 AND name = 'x' OR NOT (a < 1)",
    "SELECT d, COUNT(*) FROM e GROUP BY d HAVING COUNT(*) > 5 ORDER BY d DESC LIMIT 10 OFFSET 2",
    "INSERT INTO t (a, b) VALUES (1, 'x'), (2, NULL)",
    "UPDATE t SET a = 1, b = b + 1 WHERE id IN (1, 2, 3)",
    "DELETE FROM t WHERE a BETWEEN 1 AND 2 AND b LIKE 'x%'",
    "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT NOT NULL)",
    "SELECT * FROM a JOIN b ON a.id = b.id",
    "SELECT (SELECT 1) FROM t",
    "SELECT CASE WHEN a THEN 1 ELSE 2 END FROM t",
];

/// Fixture used for the splice-at-every-boundary test (kept short: it costs
/// `chars x snippets` runs).
const SPLICE_FIXTURE: &str = "SELECT 'x' FROM t";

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
    "--",
    "x'",
    "||",
    "<>",
    "SELECT",
    "NULL",
];

/// Parse `src`, mapping the error to its message.  Only `Ok`/`Err` matters.
fn parse(src: &str) -> Result<(), String> {
    parse_sql(src).map(|_| ())
}

fn sweep(src: &str) {
    let _ = parse(src);
}

/// Token texts of a valid fixture, via the language's own lexer.
fn token_spans(src: &str) -> Vec<std::ops::Range<usize>> {
    let values: Vec<String> = create_sql_lexer(src)
        .tokenize()
        .expect("positive fixture must lex")
        .into_iter()
        .map(|t| t.value)
        .collect();
    let refs: Vec<&str> = values.iter().map(String::as_str).collect();
    locate_spans(src, &refs)
}

#[allow(dead_code)] // not every language exercises every expectation
/// What a deep input must produce.
#[derive(Clone, Copy)]
enum Expect {
    /// `Err`, and the message must be the depth-guard refusal.
    DepthRefused,
    /// `Err`, but a different failure (a lexical error, or the grammar does
    /// not accept this shape at all) is as good: the point is not crashing.
    AnyErr,
    /// Whatever the grammar says; only a crash would fail the test.
    Anything,
}

fn assert_refused(src: String, what: &'static str, expect: Expect) {
    let outcome = on_small_stack(move || parse(&src));
    match expect {
        Expect::DepthRefused => {
            let err = outcome.expect_err(&format!("{what}: 1e5-deep input must not parse"));
            assert!(
                err.contains(parser::grammar_parser::DEPTH_EXCEEDED_MESSAGE),
                "{what}: expected the depth refusal, got: {err}"
            );
        }
        Expect::AnyErr => {
            assert!(outcome.is_err(), "{what}: expected an error");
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
const UNTERMINATED_PAIRS: &[(char, char)] = &[('(', ')'), ('\'', '\''), ('"', '"')];

/// 1e5 nested parenthesised expressions.
#[test]
fn deep_paren_nesting() {
    let src = nest_in("SELECT ", "(", ")", DEEP, "1", "");
    assert_refused(src, "deep_paren_nesting", Expect::DepthRefused);
}

/// 1e5 nested scalar subqueries `(SELECT (SELECT ...))`.
#[test]
fn deep_subquery_nesting() {
    let src = nest_in("SELECT ", "(SELECT ", ")", DEEP, "1", "");
    assert_refused(src, "deep_subquery_nesting", Expect::DepthRefused);
}

/// 1e5 nested function calls `f(f(f(...)))`.
#[test]
fn deep_call_nesting() {
    let src = nest_in("SELECT ", "f(", ")", DEEP, "1", "");
    assert_refused(src, "deep_call_nesting", Expect::DepthRefused);
}

/// 1e5 prefix unary minus signs (spaced: `--` would start a comment).
#[test]
fn deep_unary_nesting() {
    let src = nest_in("SELECT ", "- ", "", DEEP, "1", "");
    assert_refused(src, "deep_unary_nesting", Expect::DepthRefused);
}

/// 1e5 prefix `NOT`s.
#[test]
fn deep_not_nesting() {
    let src = nest_in("SELECT * FROM t WHERE ", "NOT ", "", DEEP, "a", "");
    assert_refused(src, "deep_not_nesting", Expect::DepthRefused);
}

/// 1e5 nested CASE expressions.
#[test]
fn deep_case_nesting() {
    let src = nest_in("SELECT ", "CASE WHEN a THEN ", " END", DEEP, "1", " FROM t");
    assert_refused(src, "deep_case_nesting", Expect::DepthRefused);
}

/// `SELECT 1 + 1 + 1 ...` with 1e5 operands.
#[test]
fn flat_additive_chain() {
    let build = |n: usize| ["SELECT ", operator_chain("1", "+", n).as_str(), ""].concat();
    let src = build(DEEP);
    on_small_stack(move || sweep(&src));
    assert_scales_linearly(build, sweep, "flat_additive_chain");
}

/// A WHERE clause of 1e5 `AND`ed predicates.  (20k rather than 1e5: the first chain already proves the 1e5 case; this one proves the production.)
#[test]
fn flat_and_chain() {
    let build = |n: usize| {
        [
            "SELECT * FROM t WHERE ",
            operator_chain("a = 1", "AND", n).as_str(),
            "",
        ]
        .concat()
    };
    let src = build(MID_CHAIN);
    on_small_stack(move || sweep(&src));
    assert_scales_linearly(build, sweep, "flat_and_chain");
}

/// A select list of 1e5 columns.  (20k rather than 1e5: the first chain already proves the 1e5 case; this one proves the production.)
#[test]
fn flat_column_list_chain() {
    let build = |n: usize| ["SELECT ", operator_chain("a", ",", n).as_str(), " FROM t"].concat();
    let src = build(MID_CHAIN);
    on_small_stack(move || sweep(&src));
    assert_scales_linearly(build, sweep, "flat_column_list_chain");
}

/// 1e5 `;`-separated statements.  (20k rather than 1e5: the first chain already proves the 1e5 case; this one proves the production.)
#[test]
fn flat_statement_chain() {
    let build = |n: usize| ["", operator_chain("SELECT 1", ";", n).as_str(), ""].concat();
    let src = build(MID_CHAIN);
    on_small_stack(move || sweep(&src));
    assert_scales_linearly(build, sweep, "flat_statement_chain");
}

/// A FROM clause of 1e5 joins.  (20k rather than 1e5: the first chain already proves the 1e5 case; this one proves the production.)
#[test]
fn flat_join_chain() {
    let build = |n: usize| {
        [
            "SELECT * FROM a ",
            operator_chain("JOIN b ON b.x = a.x", "", n).as_str(),
            "",
        ]
        .concat()
    };
    let src = build(MID_CHAIN);
    on_small_stack(move || sweep(&src));
    assert_scales_linearly(build, sweep, "flat_join_chain");
}

/// Unterminated deep nesting: the closers never arrive, so a recursive
/// descent has to bail at its cap (or at EOF) rather than recurse 1e4 deep.
#[test]
fn unterminated_deep_parens() {
    let src = nest_in("SELECT ", "(", "", UNTERMINATED_DEEP, "1", "");
    assert_refused(src, "unterminated_deep_parens", Expect::DepthRefused);
}
#[test]
fn unterminated_deep_subqueries() {
    let src = nest_in("SELECT ", "(SELECT ", "", UNTERMINATED_DEEP, "1", "");
    assert_refused(src, "unterminated_deep_subqueries", Expect::DepthRefused);
}
