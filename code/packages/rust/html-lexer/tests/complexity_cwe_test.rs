//! Cost must grow with the input, not with its square (CWE-400, CWE-1050).
//!
//! A time limit cannot show this: a quadratic path on a small input still
//! finishes well inside any limit generous enough for a slow machine. A
//! *ratio* can. Lex an input of size N and one of size 4N and compare:
//!
//! | cost      | time(4N) / time(N) |
//! |-----------|--------------------|
//! | linear    | about 4            |
//! | quadratic | about 16           |
//!
//! We refuse anything above [`MAX_RATIO`]. Each size is timed several times,
//! alternately, and the median taken; the tests also take turns, so they do
//! not slow each other down unevenly. These live in their own test binary so
//! that no unrelated test runs beside them.
//!
//! A loaded machine can still stall every large sample of one measurement, so
//! a ratio over the limit is measured again. Real quadratic work is over the
//! limit every time; a stall is not.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use coding_adventures_html_lexer::{create_html_lexer, HtmlLexer};

const MAX_RATIO: f64 = 8.0;
const SAMPLES: usize = 3;
/// How many separate measurements must all exceed the limit before we fail.
const ATTEMPTS: usize = 3;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn time(lexer: &mut HtmlLexer, source: &str) -> Duration {
    lexer.reset();
    let started = Instant::now();
    lexer.push(source).unwrap();
    lexer.finish().unwrap();
    started.elapsed()
}

fn median(mut samples: Vec<Duration>) -> Duration {
    samples.sort();
    samples[samples.len() / 2]
}

/// Assert that lexing `build(4 * n)` costs under `MAX_RATIO` times `build(n)`.
fn assert_linear(label: &str, n: usize, build: impl Fn(usize) -> String) {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (small, large) = (build(n), build(4 * n));
    let mut lexer = create_html_lexer().unwrap();
    // Warm up, so that buffer growth is not billed to the first sample.
    time(&mut lexer, &large);
    let mut seen = Vec::new();
    for _ in 0..ATTEMPTS {
        let ratio = measure(&mut lexer, &small, &large);
        if ratio < MAX_RATIO {
            println!("{label}: ratio {ratio:.1}");
            return;
        }
        seen.push(format!("{ratio:.1}"));
    }
    panic!("{label}: 4x the input cost {seen:?} times as much, every time");
}

/// One measurement: median time of `large` over median time of `small`.
fn measure(lexer: &mut HtmlLexer, small: &str, large: &str) -> f64 {
    let (mut fast, mut slow) = (Vec::new(), Vec::new());
    for _ in 0..SAMPLES {
        fast.push(time(lexer, small));
        slow.push(time(lexer, large));
    }
    median(slow).as_secs_f64() / median(fast).as_secs_f64()
}

#[test]
fn cwe_400_many_small_tokens_and_errors_cost_linear_work() {
    assert_linear("tokens and errors", 1_500, |n| "<a></a>\\0&".repeat(n));
}

#[test]
fn cwe_400_many_attributes_on_one_tag_cost_linear_work() {
    // One-character names keep the honest cost per attribute small, so that a
    // duplicate check that scans the earlier names stands out.
    assert_linear("attributes", 4_000, |n| {
        let mut source = String::from("<div");
        for name in ('\u{4e00}'..).take(n) {
            source.push(' ');
            source.push(name);
        }
        source.push('>');
        source
    });
}

#[test]
fn cwe_1050_repeated_openers_cost_linear_time() {
    for unit in ["&", "<", "</", "<!", "<!--", "&#", "&amp", "--!", "]]"] {
        assert_linear(unit, 4_000 / unit.len(), |n| unit.repeat(n));
    }
}

// Each of these grows a single buffer. Plain characters are cheap, so the
// runs are long: a per-character scan or copy of the buffer has to outweigh
// the honest work before it shows.

#[test]
fn cwe_1050_long_text_costs_linear_time() {
    // The cheapest path per character, hence the longest run.
    assert_linear("text", 150_000, |n| "a".repeat(n));
}

#[test]
fn cwe_1050_long_names_cost_linear_time() {
    assert_linear("name", 30_000, |n| format!("<{}", "a".repeat(n)));
}

#[test]
fn cwe_1050_long_comments_and_references_cost_linear_time() {
    assert_linear("comment", 30_000, |n| format!("<!--{}", "a".repeat(n)));
    assert_linear("reference", 30_000, |n| format!("&{}", "a".repeat(n)));
}
