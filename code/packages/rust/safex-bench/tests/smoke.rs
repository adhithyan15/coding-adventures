//! A fast check that the harness measures what it says. Nothing here reads a
//! corpus or a clock: the patterns are written here and time is a counter.

#[test]
fn comparable_capture_output_and_cache_lifetimes() {
    // Repeat inside a capture: captures *inside* repetition are deliberately
    // refused by SafeX, so they are outside this shared output contract.
    for (pattern, text) in [
        ("(a)(b)?", "a ab aa"),
        ("(a+)", "aaa a"),
        ("(é)(z)?", "é éz"),
        ("(a*)", "ba"),
        ("a", "baa"),
        ("(a)", "bbb"),
    ] {
        let re = safex_regex::compile(pattern, &safex_bench::engines::bench_options()).unwrap();
        let expected = re.find_all(text).unwrap();
        let mut pike = Pike::new(pattern).unwrap();
        // Call twice so both empty/new and previously used caches are covered.
        for _ in 0..2 {
            assert_eq!(pike.find_all_captures(text, false), expected, "{pattern}");
            assert_eq!(pike.find_all_captures(text, true), expected, "{pattern}");
        }
    }
}

use safex_bench::chunks::{names_g_or_verb, Cuts, CHUNK_BYTES};
use safex_bench::clock::{measure, Clock, Sampling};
use safex_bench::engines::{
    agree, engines, shim_answer, Engine, Failed, Latch, Pike, Prefiltering, Span,
    WORKLOAD_CHECK_BYTES,
};
use safex_bench::h1::{
    self, dense_kind, pikevm_work, ratio_medians, stratum, PatternRows, Row, BASELINE, SCHEMA,
    WORKLOADS,
};
use safex_bench::h2::{self, Backtracker, Bounds, Ecosystem, Outcome};
use safex_bench::h4;
use safex_bench::inputs::{dense_miss_text, hit_text, miss_text, Rng};
use safex_bench::report;
use safex_bench::stats::{
    bootstrap_median, cluster_bootstrap_median, growth_exponent, interval_rank, summarise, wilson,
};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

/// Time that moves `step` at each reading, and further when told to.
struct Fake {
    now: Rc<Cell<u64>>,
    step: u64,
}

impl Fake {
    fn new(step: u64) -> Self {
        Self {
            now: Rc::new(Cell::new(0)),
            step,
        }
    }
}

impl Clock for Fake {
    fn now_ns(&mut self) -> u64 {
        self.now.set(self.now.get() + self.step);
        self.now.get()
    }
}

#[test]
fn statistics() {
    // The textbook order-statistic ranks for the median.
    assert_eq!(interval_rank(5), None);
    assert_eq!(interval_rank(6), Some(1));
    assert_eq!(interval_rank(30), Some(10));
    let s = summarise(&[5.0, 1.0, 3.0, 2.0, 4.0, 6.0, 7.0]).unwrap();
    assert_eq!((s.median, s.ci), (4.0, Some((1.0, 7.0))));
    let (low, high) = wilson(0, 10).unwrap();
    assert!(low == 0.0 && (high - 0.2775).abs() < 0.001, "{low} {high}");
    assert_eq!(wilson(1, 0), None);
    let k = growth_exponent(&[(1.0, 3.0), (2.0, 12.0), (4.0, 48.0)]).unwrap();
    assert!((k - 2.0).abs() < 1e-9);
}

#[test]
fn a_failed_operation_is_not_timed() {
    let sampling = Sampling {
        samples: 6,
        min_sample_ns: 10,
    };
    let mut clock = Fake::new(10);
    assert!(measure(&mut clock, sampling, &mut || Err("budget".into())).is_err());
    let timed = measure(&mut clock, sampling, &mut || Ok(())).unwrap();
    assert_eq!((timed.n, timed.median), (6, 10.0));
}

#[test]
fn every_workload_agrees_and_is_what_it_claims() {
    let (miss, hit) = (
        miss_text(WORKLOAD_CHECK_BYTES),
        hit_text(WORKLOAD_CHECK_BYTES),
    );
    for &(name, pattern) in WORKLOADS {
        let mut all = engines(pattern).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(all.len() >= 3, "{name}");
        assert_eq!(
            agree(&mut all, &miss).unwrap(),
            0,
            "{name} on the miss text"
        );
        assert!(agree(&mut all, &hit).unwrap() > 0, "{name} on the hit text");
    }
}

/// How many places the PikeVM's prefilter reports in `text`.
fn candidates(pattern: &str, text: &str) -> usize {
    let pike = Pike::new(pattern).unwrap();
    assert!(pike.has_prefilter(), "{pattern}: no prefilter");
    pike.candidates(text)
}

/// How many bytes of `text` a match of the workload could begin with.
fn first_characters(name: &str, text: &str) -> usize {
    let first: fn(u8) -> bool = match name {
        "literal" => |b| b == b'n',
        "keywords" => |b| b"SHWIA".contains(&b),
        "date" | "ipv4" | "digits" => |b| b.is_ascii_digit(),
        "email-like" => |b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._+-".contains(&b),
        "hex-colour" => |b| b == b'#',
        "log-captures" => |b| b == b'E' || b == b'W',
        "suffix" => |b| b.is_ascii_lowercase(),
        "quoted" => |b| b == b'"',
        other => panic!("no first characters for {other}"),
    };
    text.bytes().filter(|&b| first(b)).count()
}

/// At least one in every 32 bytes.
fn dense_enough(count: usize, text: &str) -> bool {
    count >= text.len() / 32
}

#[test]
fn the_dense_miss_text_misses_and_keeps_both_engines_starting() {
    let sparse = miss_text(WORKLOAD_CHECK_BYTES);
    for &(name, pattern) in WORKLOADS {
        let text = dense_miss_text(name, WORKLOAD_CHECK_BYTES).unwrap();
        assert_eq!(text.len(), sparse.len(), "{name}");
        assert_eq!(dense_miss_text(name, text.len()).unwrap(), text, "{name}");
        // `agree` runs every engine, SafeX and the PikeVM among them.
        let mut all = engines(pattern).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(agree(&mut all, &text).unwrap(), 0, "{name}");

        // A digit is a match and so is a second quote, so these two cannot
        // be full of the characters a match begins with.
        match name {
            "digits" => assert_eq!(first_characters(name, &text), 0),
            "quoted" => {
                assert!(text.starts_with('"'));
                assert_eq!(first_characters(name, &text), 1);
            }
            _ => assert!(dense_enough(first_characters(name, &text), &text), "{name}"),
        }

        if !Pike::new(pattern).unwrap().has_prefilter() {
            continue;
        }
        let found = candidates(pattern, &text);
        match name {
            // The prefilter finds only whole matches here, so a text with
            // no match gives it nothing to report.
            "literal" | "keywords" | "digits" => assert_eq!(found, 0, "{name}"),
            "quoted" => assert_eq!(found, 1, "{name}"),
            _ => assert!(dense_enough(found, &text), "{name}: {found} candidates"),
        }
    }
    assert!(dense_miss_text("no such workload", 64).is_none());
}

/// The control: the density checks do fail on a sparse text.
#[test]
fn a_sparse_text_is_not_dense() {
    let sparse = miss_text(WORKLOAD_CHECK_BYTES);
    for name in ["literal", "keywords", "hex-colour", "log-captures"] {
        assert!(
            !dense_enough(first_characters(name, &sparse), &sparse),
            "{name}"
        );
    }
    for name in ["hex-colour", "log-captures"] {
        let (_, pattern) = WORKLOADS.iter().find(|w| w.0 == name).unwrap();
        assert!(
            !dense_enough(candidates(pattern, &sparse), &sparse),
            "{name}"
        );
    }
}

/// H1 compares SafeX with a PikeVM that has a prefilter. Which workloads get
/// one is written out for all of them, so that a change in how `regex`
/// extracts literals, after an upgrade, is noticed.
#[test]
fn the_h1_baseline_has_a_prefilter_where_the_pattern_allows_one() {
    let expected = [
        ("literal", true),
        ("keywords", true),
        // `\d` is every Unicode digit: too many to search for.
        ("date", false),
        // The alternatives multiply out to too many prefixes.
        ("ipv4", false),
        // A class of 40 characters.
        ("email-like", false),
        ("hex-colour", true),
        ("log-captures", true),
        // A match may start with any letter.
        ("suffix", false),
        ("quoted", true),
        // Ten possible first bytes are few enough.
        ("digits", true),
    ];
    let actual: Vec<(&str, bool)> = WORKLOADS
        .iter()
        .map(|&(name, pattern)| (name, Pike::new(pattern).unwrap().has_prefilter()))
        .collect();
    assert_eq!(actual, expected);
}

/// The workloads whose prefilter finds only real matches are not judged.
/// Which ones those are is worked out from each pattern, and pinned here.
#[test]
fn exactly_the_whole_match_prefilters_are_in_the_scan_stratum() {
    let scan: Vec<&str> = WORKLOADS
        .iter()
        .filter(|(_, pattern)| stratum(&Pike::new(pattern).unwrap()).0 == "scan")
        .map(|&(name, _)| name)
        .collect();
    assert_eq!(scan, ["literal", "keywords", "digits"]);
}

#[test]
fn a_prefilter_is_exact_only_if_every_candidate_is_a_match() {
    let of = |pattern: &str| stratum(&Pike::new(pattern).unwrap());
    assert_eq!(of("needle"), ("scan", "prefilter-exact"));
    // Every `ab` found is a match, although a longer one may follow.
    assert_eq!(of("ab(?:cd)*"), ("scan", "prefilter-exact"));
    // More must follow the literal, or the text around it matters.
    assert_eq!(of("needle[0-9]"), ("headline", "prefilter-inexact"));
    assert_eq!(of(r"\bneedle\b"), ("headline", "prefilter-inexact"));
    assert_eq!(of("(?m)^needle"), ("headline", "prefilter-inexact"));
    assert_eq!(of("[a-z]+ing"), ("headline", "no-prefilter"));
}

/// An anchored search never calls its prefilter, so it does not count.
#[test]
fn an_anchored_pattern_has_no_prefilter() {
    let has = |pattern: &str| Pike::new(pattern).unwrap().has_prefilter();
    assert!(!has("^needle"));
    assert!(!has(r"\Aneedle"));
    // The controls: unanchored, and anchored only at line starts.
    assert!(has("needle"));
    assert!(has("(?m)^needle"));
}

/// A report names its baseline, and an earlier result file, which has no
/// `baseline` field, is not passed off as one with a prefilter.
#[test]
fn the_report_names_the_h1_baseline() {
    let new = json!({ "mode": "full", "machine": {}, "h1": { "baseline": BASELINE } });
    assert!(report::markdown(&new).contains("Baseline: regex-pikevm+prefilter."));
    let old = json!({ "mode": "full", "machine": {}, "h1": {} });
    assert!(report::markdown(&old).contains("without a prefilter"));
}

/// An engine that loses the last match: the agreement check must see it.
struct Forgetful(Box<dyn Engine>);

impl Engine for Forgetful {
    fn name(&self) -> &'static str {
        "forgetful"
    }
    fn is_match(&mut self, text: &str) -> Result<bool, String> {
        self.0.is_match(text)
    }
    fn find(&mut self, text: &str) -> Result<Option<Span>, String> {
        self.0.find(text)
    }
    fn find_all(&mut self, text: &str) -> Result<Vec<Span>, String> {
        let mut all = self.0.find_all(text)?;
        all.pop();
        Ok(all)
    }
}

#[test]
fn a_wrong_engine_is_caught() {
    let mut all = engines("[0-9]+").unwrap();
    let broken = engines("[0-9]+").unwrap().swap_remove(1);
    all.push(Box::new(Forgetful(broken)));
    assert_eq!(
        agree(&mut all, "a1 b22"),
        Err("forgetful differs on find_all".to_owned())
    );
    let mut lone = engines("a").unwrap();
    lone.truncate(1);
    assert!(agree(&mut lone, "a").is_err());
}

/// A backtracker whose time on a text is a chosen function of its length.
struct Scripted {
    now: Rc<Cell<u64>>,
    cost: fn(u64) -> u64,
}

impl Backtracker for Scripted {
    fn search(&mut self, text: &str, _: &mut dyn FnMut() -> bool) -> Outcome {
        self.now
            .set(self.now.get() + (self.cost)(text.len() as u64));
        Outcome::NoMatch
    }
}

#[test]
fn the_screen_tells_quadratic_from_linear() {
    let config = h2::Config {
        families: 4,
        short: 1_000,
        floor_ns: 1_000,
        deadline_ns: u64::MAX,
    };
    for (cost, slow) in [((|n| n * n) as fn(u64) -> u64, true), (|n| n * 10, false)] {
        let mut clock = Fake::new(1);
        let mut engine = Scripted {
            now: clock.now.clone(),
            cost,
        };
        let found = h2::screen(&mut clock, config, "a*b", &mut engine);
        assert_eq!(found.unwrap().is_some(), slow);
    }
}

#[test]
fn the_bound_check_counts_a_violation_and_real_runs_stay_within_it() {
    let mut bounds = Bounds::default();
    bounds.record(11, Some(10));
    bounds.record(10, Some(10));
    bounds.record(1, None);
    assert_eq!((bounds.runs, bounds.violations, bounds.errors), (3, 1, 1));

    let corpus = vec![
        (Ecosystem::Pypi, "^(a+)+$".to_owned()),
        (Ecosystem::Npm, r"(\d+)*x".to_owned()),
    ];
    let config = h2::Config {
        families: 8,
        short: 500,
        floor_ns: 1,
        deadline_ns: u64::MAX,
    };
    let result = h2::run(&mut Fake::new(1), config, &corpus, None);
    assert_eq!(result["safex_translated"], 2);
    assert_eq!(result["bound"]["violations"], 0);
    assert_eq!(result["bound"]["typed_budget_errors"], 0);
    // The runs did real work: a ratio of nothing would pass trivially.
    assert!(result["bound"]["worst_steps_over_bound"].as_f64().unwrap() > 0.0);
    assert!(result["backtracker"].is_null());
}

#[test]
fn a_safex_error_on_a_slow_pattern_is_not_linear_growth() {
    // Every search "hits the limit", so the pattern counts as slow at once;
    // the sixteenfold text then passes SafeX's input budget.
    struct Slow;
    impl Backtracker for Slow {
        fn search(&mut self, _: &str, _: &mut dyn FnMut() -> bool) -> Outcome {
            Outcome::Limit
        }
    }
    let config = h2::Config {
        families: 1,
        short: (1 << 20) + 1,
        floor_ns: 1,
        deadline_ns: u64::MAX,
    };
    let corpus = vec![(Ecosystem::Pypi, "a*b".to_owned())];
    let factory = |_: &str| Some(Box::new(Slow) as Box<dyn Backtracker>);
    let result = h2::run(&mut Fake::new(1), config, &corpus, Some(&factory));
    let b = &result["backtracker"];
    assert_eq!(b["super_linear_compiled_by_safex"], 1);
    assert_eq!(b["safex_growth_unknown"], 1);
}

#[test]
fn hand_written_validators_are_judged() {
    let loose = ("ipv4".to_owned(), r"^(\d{1,3}\.){3}\d{1,3}$".to_owned());
    let other = ("ipv4".to_owned(), "^nothing$".to_owned());
    let result = h4::run(&[loose, other]);
    let formats = result["formats"].as_array().unwrap();
    let ipv4 = formats.iter().find(|f| f["format"] == "ipv4").unwrap();
    assert_eq!(ipv4["built_in_passes"], true, "{ipv4}");
    assert_eq!(ipv4["screened_out_accepts_no_valid_vector"], 1);
    assert_eq!(ipv4["hand_written"]["core_false_accept"]["failing"], 1);
    assert_eq!(ipv4["hand_written"]["core_false_reject"]["failing"], 0);
    // A format whose built-in does not pass gets no comparison.
    for f in formats {
        assert_eq!(
            f["built_in_passes"] == false,
            f["hand_written"].is_null(),
            "{f}"
        );
    }
}

#[test]
fn the_report_marks_a_smoke_run() {
    let results = json!({ "mode": "smoke", "machine": { "cpu": "x" } });
    assert!(report::markdown(&results).contains("None of these numbers"));
    let full = json!({ "mode": "full", "machine": {} });
    assert!(!report::markdown(&full).contains("Smoke run"));
}

#[test]
fn a_shim_error_is_never_a_non_match() {
    assert_eq!(shim_answer("x", 1), Ok(true));
    assert_eq!(shim_answer("x", 0), Ok(false));
    for code in [-1, 2, i32::MIN] {
        assert!(shim_answer("x", code).is_err(), "{code}");
    }
    // After a failure the object is not called again, whatever it would say.
    let mut latch = Latch::default();
    assert_eq!(latch.answer("x", 0), Ok(false));
    assert!(latch.check("x").is_ok());
    assert!(latch.answer("x", -1).is_err());
    assert!(latch.check("x").is_err());
    let mut all = engines("zz").unwrap();
    all.push(Box::new(Failed {
        name: "re2",
        why: "re2 failed".to_owned(),
    }));
    // "a" does not match: a failed engine must still not agree.
    assert_eq!(agree(&mut all, "a"), Err("re2 failed".to_owned()));
}

/// A backtracker that always fails, for one test of the screen.
struct Broken;

impl Backtracker for Broken {
    fn search(&mut self, _: &str, _: &mut dyn FnMut() -> bool) -> Outcome {
        Outcome::Error
    }
}

#[test]
fn an_engine_error_is_not_a_linear_pattern() {
    let config = h2::Config {
        families: 4,
        short: 100,
        floor_ns: 1,
        deadline_ns: u64::MAX,
    };
    let found = h2::screen(&mut Fake::new(1), config, "a*b", &mut Broken);
    assert_eq!(found.unwrap_err(), h2::ScreenFailed::EngineError);

    let corpus = vec![(Ecosystem::Pypi, "a*b".to_owned())];
    let factory = |_: &str| Some(Box::new(Broken) as Box<dyn Backtracker>);
    let result = h2::run(&mut Fake::new(1), config, &corpus, Some(&factory));
    let b = &result["backtracker"];
    assert_eq!(b["screened"], 0);
    assert_eq!(b["not_screened_engine_error"], 1);
    assert_eq!(b["controls"]["passed"], false);
}

/// A backtracker that spends `cost(length)` of fake time, `CHUNK_BYTES` of
/// text at a time, and stops when asked: a chunked search as PCRE2's is.
struct Chunked {
    now: Rc<Cell<u64>>,
    cost: fn(u64) -> u64,
}

impl Backtracker for Chunked {
    fn search(&mut self, text: &str, expired: &mut dyn FnMut() -> bool) -> Outcome {
        let total = (self.cost)(text.len() as u64);
        let chunks = (text.len() as u64).div_ceil(CHUNK_BYTES as u64).max(1);
        for i in 0..chunks {
            self.now.set(self.now.get() + total / chunks);
            if i + 1 < chunks && expired() {
                return Outcome::Stopped;
            }
        }
        Outcome::NoMatch
    }
}

fn chunked_screen(cost: fn(u64) -> u64, deadline_ns: u64) -> Result<bool, h2::ScreenFailed> {
    let config = h2::Config {
        families: 2,
        short: 1_000,
        floor_ns: 1_000,
        deadline_ns,
    };
    let mut clock = Fake::new(1);
    let mut engine = Chunked {
        now: clock.now.clone(),
        cost,
    };
    h2::screen(&mut clock, config, "a*b", &mut engine).map(|found| found.is_some())
}

/// The deadline: a stopped search counts as growth only when the time it
/// ran already is; otherwise the pattern is not screened, and never linear.
#[test]
fn a_search_stopped_at_the_deadline_is_judged_by_a_lower_bound() {
    let quadratic: fn(u64) -> u64 = |n| n * n;
    // Short: 10^6. Long: 1.6 x 10^7, stopped past 10^7: at least 10 times.
    assert_eq!(chunked_screen(quadratic, 10_000_000), Ok(true));
    // Stopped past 4 x 10^6: at least 4 times, which is no finding.
    assert_eq!(
        chunked_screen(quadratic, 4_000_000),
        Err(h2::ScreenFailed::Deadline)
    );
    // Not even the short text finished.
    assert_eq!(
        chunked_screen(quadratic, 100_000),
        Err(h2::ScreenFailed::Deadline)
    );
    // Linear and within the deadline: screened, and linear.
    assert_eq!(chunked_screen(|n| n * 10, 10_000_000), Ok(false));
    // The control: without a deadline the quadratic one is found as before.
    assert_eq!(chunked_screen(quadratic, u64::MAX), Ok(true));
}

#[test]
fn a_pattern_stopped_at_the_deadline_is_counted_apart() {
    let config = h2::Config {
        families: 2,
        short: 1_000,
        floor_ns: 1_000,
        deadline_ns: 100_000,
    };
    let corpus = vec![(Ecosystem::Pypi, "a*b".to_owned())];
    let factory = |_: &str| {
        Some(Box::new(Chunked {
            now: Rc::new(Cell::new(0)),
            cost: |n| n * n,
        }) as Box<dyn Backtracker>)
    };
    // The fake clock does not see this engine's time, so give the clock a
    // step past the deadline: every reading after the first expires it.
    let result = h2::run(&mut Fake::new(200_000), config, &corpus, Some(&factory));
    let b = &result["backtracker"];
    assert_eq!(b["screened"], 0);
    assert_eq!(b["not_screened_deadline"], 1);
    assert_eq!(b["not_screened_engine_error"], 0);
    assert_eq!(b["super_linear"], 0);
}

/// Each chunk's last start, and the next chunk's first, as the rules say.
#[test]
fn chunks_are_cut_where_a_call_may_begin() {
    let text = "a".repeat(600);
    assert_eq!(Cuts::None.chunk(&text, 0), None);
    assert_eq!(Cuts::Anywhere.chunk(&text, 0), Some((256, 257)));
    assert_eq!(Cuts::Anywhere.chunk(&text, 257), Some((513, 514)));
    // The rest fits in one call.
    assert_eq!(Cuts::Anywhere.chunk(&text, 514), None);
    // A cut never splits a character: 'é' is two bytes.
    let wide = "é".repeat(300);
    let (last, next) = Cuts::Anywhere.chunk(&wide, 0).unwrap();
    assert!(wide.is_char_boundary(last) && wide.is_char_boundary(next));
    assert_eq!((last, next), (256, 258));
    // Line-start patterns are cut just after a newline at or past 256 bytes.
    let lines = format!(
        "{}\n{}\n{}",
        "x".repeat(300),
        "y".repeat(10),
        "z".repeat(300)
    );
    assert_eq!(Cuts::AfterNewline.chunk(&lines, 0), Some((300, 301)));
    // No newline far enough on: one call for the rest.
    assert_eq!(Cuts::AfterNewline.chunk(&"x".repeat(600), 0), None);
    // Every start is in exactly one chunk.
    for cuts in [Cuts::Anywhere, Cuts::AfterNewline] {
        let (mut from, mut covered) = (0, 0);
        while let Some((last, next)) = cuts.chunk(&lines, from) {
            assert!(from <= last && last < next && next <= lines.len());
            covered += next - from;
            from = next;
        }
        assert_eq!(covered + (lines.len() + 1 - from), lines.len() + 1);
    }
}

/// What PCRE2 reads as `\G` or a verb, and what it reads as literal text.
#[test]
fn only_a_real_g_or_verb_keeps_one_call() {
    for pattern in [
        r"\Gab",
        r"a(*COMMIT)b",
        r"(*SKIP)x",
        r"[a]\G",
        // Unclosed: when unsure, one call.
        r"[abc",
        r"\Qabc",
        r"[[:alpha:",
        // The second security review's cases: comments, flags with `x`,
        // what PCRE2 skips at a class start, `\c`, broken POSIX names and
        // callouts.
        "(?#[)(*COMMIT)]",
        "(?x)#[\n(*COMMIT)]",
        "(?x)#\\Q\n(*COMMIT)\\E",
        r"[\E][](*COMMIT)]",
        r"[\Q\E](*COMMIT)",
        r"[^\E](*COMMIT)",
        "(?xx)[ ](*COMMIT)]",
        r"\c[(*COMMIT)]",
        r"\c\(*COMMIT)",
        r"[\c][](*COMMIT)]",
        "[[:](*COMMIT)[:]]",
        "(?C\"[\")(*COMMIT)]",
        "(?#[)\\G]",
        "(?P=name)",
        // The third review's: a quote inside what only looks like a name.
        r"[[:\Q[:\E:](*COMMIT)]",
        r"[[:\Q[:\E:]\G]",
        "[[:al]pha:](*COMMIT)]",
    ] {
        assert!(names_g_or_verb(pattern), "{pattern}");
    }
    for pattern in [
        // An escaped parenthesis, repeated: the phone-number shape.
        r"\(*\d{3}\)*-\d{4}",
        r"[(*]+",
        r"[^]](*",
        r"[]]+",
        r"\\Gx",
        r"\Q(*COMMIT)\E",
        r"[[:alpha:](*]",
        r"a\(*b",
        "plain",
        // Groups whose syntax holds no free text.
        r"(?:\(*\d+)",
        r"(?i)\(*a",
        r"(?<year>\d{4})\(*",
        r"(?P<n>a)(?=b)(?!c)(?<=d)(?<!e)(?>f)",
    ] {
        // "[^]](*": the class is `[^]]`, then `(*` is real.
        let real = pattern == "[^]](*";
        assert_eq!(names_g_or_verb(pattern), real, "{pattern}");
    }
}

#[test]
fn a_search_without_a_deadline_is_counted() {
    struct Unbounded;
    impl Backtracker for Unbounded {
        fn search(&mut self, _: &str, _: &mut dyn FnMut() -> bool) -> Outcome {
            Outcome::NoMatch
        }
        fn deadline_holds(&self) -> bool {
            false
        }
    }
    let config = h2::Config {
        families: 1,
        short: 100,
        floor_ns: 1,
        deadline_ns: u64::MAX,
    };
    let corpus = vec![
        (Ecosystem::Pypi, "a*b".to_owned()),
        (Ecosystem::Pypi, "x".to_owned()),
    ];
    let factory = |_: &str| Some(Box::new(Unbounded) as Box<dyn Backtracker>);
    let result = h2::run(&mut Fake::new(1), config, &corpus, Some(&factory));
    assert_eq!(result["backtracker"]["searched_without_deadline"], 2);
}

/// Each line of the table in [`pikevm_work`]'s documentation.
#[test]
fn a_row_is_classified_by_the_prefilter_and_the_vm_bytes() {
    use Prefiltering::{Absent, Exact, Inexact};
    // An exact prefilter is a scan whatever the bytes. Without a prefilter,
    // too little VM work is not a scan.
    assert_eq!(pikevm_work(Absent, 2047, 4096), "idle");
    assert_eq!(pikevm_work(Absent, 2048, 4096), "vm");
    assert_eq!(pikevm_work(Exact, 4096, 4096), "scan");
    assert_eq!(pikevm_work(Inexact, 0, 4096), "scan");
    assert_eq!(pikevm_work(Inexact, 2047, 4096), "scan");
    assert_eq!(pikevm_work(Inexact, 2048, 4096), "vm");
    assert_eq!(dense_kind("quoted"), "single-run");
    assert_eq!(dense_kind("date"), "restarts");
    // A corpus-like pattern: inexact, and nothing in the hit text.
    let pike = Pike::new("zebra[0-9]").unwrap();
    let hit = hit_text(WORKLOAD_CHECK_BYTES);
    assert_eq!(pike.classify(), Inexact);
    assert_eq!((pike.candidates(&hit), pike.vm_bytes(&hit)), (0, 0));
}

/// The count on texts small enough to follow by hand.
#[test]
fn vm_bytes_counts_the_bytes_stepped_with_a_thread() {
    // The prefilter is the one byte `#`: `\d` is every Unicode digit, too
    // many to expand. (`#[0-9]` would be ten exact two-byte literals.)
    let pike = Pike::new(r"#\d").unwrap();
    assert_eq!(pike.classify(), Prefiltering::Inexact);
    // The `#`, and the byte on which its thread dies.
    assert_eq!(pike.vm_bytes("xx#xxxx"), 2);
    // A match counts as live in full.
    assert_eq!(pike.vm_bytes("xx#1xxx"), 2);
    assert_eq!(pike.vm_bytes("xxxxxxx"), 0);
    // Without a prefilter every byte is stepped.
    assert_eq!(Pike::new("[a-z]+[0-9]").unwrap().vm_bytes("!!!!"), 4);
    // Anchored at the start: nothing is stepped once that thread is gone.
    assert_eq!(Pike::new("^abc").unwrap().vm_bytes("abxxxxxx"), 3);
}

/// Control 1: many candidates, little VM work. A count of candidates would
/// have judged this scan.
#[test]
fn many_short_lived_candidates_are_a_scan() {
    // An `r`, then a digit: the hit text is full of `r`s, none before a
    // digit.
    let pike = Pike::new(r"r\d").unwrap();
    assert_eq!(pike.classify(), Prefiltering::Inexact);
    let hit = hit_text(WORKLOAD_CHECK_BYTES);
    assert!(pike.candidates(&hit) > hit.len() / 32);
    let live = pike.vm_bytes(&hit);
    assert!(2 * live < hit.len(), "{live}");
    assert_eq!(pikevm_work(pike.classify(), live, hit.len()), "scan");
}

/// Control 2: one candidate, and the VM runs to the end. No rule names
/// `quoted`.
#[test]
fn one_long_run_is_vm_work() {
    let (_, pattern) = WORKLOADS.iter().find(|w| w.0 == "quoted").unwrap();
    let pike = Pike::new(pattern).unwrap();
    let text = dense_miss_text("quoted", WORKLOAD_CHECK_BYTES).unwrap();
    assert_eq!(pike.candidates(&text), 1);
    let live = pike.vm_bytes(&text);
    assert_eq!(pikevm_work(pike.classify(), live, text.len()), "vm");
}

/// Each workload's VM bytes on its sparse, dense and hit texts, of 4096.
#[test]
fn the_vm_bytes_of_every_workload_are_pinned() {
    let sparse = miss_text(WORKLOAD_CHECK_BYTES);
    let hit = hit_text(WORKLOAD_CHECK_BYTES);
    let actual: Vec<(&str, [usize; 3])> = WORKLOADS
        .iter()
        .map(|&(name, pattern)| {
            let pike = Pike::new(pattern).unwrap();
            let dense = dense_miss_text(name, WORKLOAD_CHECK_BYTES).unwrap();
            let of = |text: &str| pike.vm_bytes(text);
            (name, [of(&sparse), of(&dense), of(&hit)])
        })
        .collect();
    let expected = [
        ("literal", [0, 0, 42]),
        ("keywords", [0, 0, 340]),
        ("date", [4096, 4096, 4096]),
        ("ipv4", [4096, 4096, 4096]),
        ("email-like", [4096, 4096, 4096]),
        ("hex-colour", [0, 4096, 273]),
        ("log-captures", [0, 3776, 684]),
        ("suffix", [4096, 4096, 4096]),
        ("quoted", [0, 4096, 601]),
        ("digits", [0, 0, 1136]),
    ];
    assert_eq!(actual, expected);
}

/// The simulation against the real PikeVM on made-up texts with no match: it
/// reaches no match either, and it steps no byte exactly when the prefilter
/// reports nowhere to start.
#[test]
fn the_simulation_agrees_with_the_pikevm_where_there_is_no_match() {
    const PIECES: &[&str] = &[
        "needle", "need", "zebra", "e", "#", "#abc12", "ERROR", "WARN ", ": ", "\"", "1", "x", " ",
        "\n", "é", "Sherloc", "-",
    ];
    let mut patterns: Vec<&str> = WORKLOADS.iter().map(|w| w.1).collect();
    patterns.extend([
        r"#\d",
        r#""\d"#,
        "needle[0-9]",
        r"\bneedle\b",
        "(?m)^needle$",
    ]);
    let mut rng = Rng::new(0x5AFE_7E57);
    let (mut started, mut idle) = (0, 0);
    for pattern in patterns {
        let mut pike = Pike::new(pattern).unwrap();
        if !pike.has_prefilter() {
            continue;
        }
        let mut tested = 0;
        for _ in 0..400 {
            let text: String = (0..rng.below(12))
                .map(|_| PIECES[rng.below(PIECES.len())])
                .collect();
            if !pike.find_all(&text).unwrap().is_empty() {
                continue;
            }
            tested += 1;
            let run = pike.simulate(&text, &[]);
            assert!(!run.reached_match, "{pattern} on {text:?}");
            let none = pike.candidates(&text) == 0;
            assert_eq!(run.live_bytes == 0, none, "{pattern} on {text:?}");
            if none {
                idle += 1;
            } else {
                started += 1;
            }
        }
        assert!(tested > 20, "{pattern}: {tested}");
    }
    assert!(started > 100 && idle > 100, "{started} {idle}");
    // The control: where there is a match the simulation can see it.
    let pike = Pike::new("needle[0-9]").unwrap();
    assert!(pike.simulate("needle1", &[]).reached_match);
}

fn row(operation: &'static str, ratio: f64, work: &'static str, judged: bool) -> Row {
    Row {
        operation,
        ratio,
        pikevm_work: work,
        judged,
    }
}

/// Unjudged rows, whatever their ratios, leave the judged medians alone.
#[test]
fn the_headline_excludes_unjudged_rows() {
    let patterns = [
        PatternRows {
            corpus: false,
            rows: vec![
                row("is_match", 900.0, "vm", false),
                row("find_dense", 1.0, "vm", true),
            ],
        },
        PatternRows {
            corpus: true,
            rows: vec![row("find_all", 100.0, "scan", false)],
        },
        PatternRows {
            corpus: true,
            rows: vec![row("find_all", 3.0, "vm", true)],
        },
        PatternRows {
            corpus: true,
            rows: vec![row("find_all", 500.0, "idle", false)],
        },
    ];
    let m = ratio_medians(&patterns);
    assert_eq!(m["all_searches"]["median"], 2.0);
    assert_eq!(m["all_searches"]["rows"], 2);
    assert_eq!(m["all_searches"]["patterns"], 2);
    assert_eq!(m["all_searches_workloads"]["median"], 1.0);
    assert_eq!(m["all_searches_corpus"]["median"], 3.0);
    assert_eq!(m["unjudged_scan"]["median"], 100.0);
    assert_eq!(m["unjudged_sparse_vm"]["median"], 900.0);
    assert_eq!(m["unjudged_idle"]["median"], 500.0);
    assert!(m.get("bar").is_none());
    assert!(m.get("within_bar").is_none());
    assert!(m["all_searches"]["covers"].is_string());
    assert!(m["is_match_dense"].is_null());
    assert!(m.get("scan").is_none());
}

/// Whole patterns are resampled: rows of one pattern are not independent.
#[test]
fn the_bootstrap_resamples_patterns() {
    let five: Vec<Vec<f64>> = (0..5).map(|i| vec![f64::from(i); 10]).collect();
    let s = cluster_bootstrap_median(&five, 2_000).unwrap();
    assert_eq!((s.n, s.median, s.ci), (50, 2.0, None));
    let eight: Vec<Vec<f64>> = (0..8).map(|i| vec![f64::from(i); 10]).collect();
    let flat: Vec<f64> = eight.concat();
    let (low, high) = cluster_bootstrap_median(&eight, 2_000).unwrap().ci.unwrap();
    let (rlow, rhigh) = bootstrap_median(&flat, 2_000).unwrap().ci.unwrap();
    assert!(high - low > rhigh - rlow, "{low} {high} {rlow} {rhigh}");
    assert!(cluster_bootstrap_median(&[Vec::new()], 2_000).is_none());
}

/// Judged rows that are not VM rows, found again from the results alone and
/// without the harness's own classifier.
fn wrongly_judged(patterns: &Value) -> Vec<String> {
    let mut wrong = Vec::new();
    for p in patterns.as_array().unwrap() {
        for (operation, r) in p["rows"].as_object().unwrap() {
            // A scan, or idle.
            let no_vm_work = p["stratum_reason"] == "prefilter-exact"
                || 2 * r["pikevm_vm_bytes"].as_u64().unwrap() < r["bytes"].as_u64().unwrap();
            let sparse = operation == "is_match" || operation == "find";
            if r["judged"] == true && (no_vm_work || sparse) {
                wrong.push(format!("{} {operation}", p["name"]));
            }
        }
    }
    wrong
}

/// A small whole run: what is judged, what the corpus adds, and the schema.
#[test]
fn a_run_judges_only_vm_rows() {
    let config = h1::Config {
        sampling: Sampling {
            samples: 1,
            min_sample_ns: 1,
        },
        haystack_bytes: WORKLOAD_CHECK_BYTES,
        iteration_sizes: vec![8],
        corpus_patterns: 3,
    };
    // One whose prefilter finds nothing in the hit text, one without any, and
    // one anchored.
    let corpus = [
        "zebra[0-9]".to_owned(),
        "[a-z]+ing".to_owned(),
        "^abc$".to_owned(),
    ];
    let result = h1::run(&mut Fake::new(1), &config, &corpus);
    assert_eq!(result["schema"], SCHEMA);
    assert_eq!(result["failures"], json!([]));
    assert_eq!(result["corpus"]["measured"], 3);
    assert_eq!(result["corpus"]["rows_judged"], 1);
    assert_eq!(result["corpus"]["rows_dropped_as_scan"], 1);
    assert_eq!(result["corpus"]["rows_dropped_as_idle"], 1);
    let medians = &result["safex_time_over_pikevm"];
    assert_eq!(medians["all_searches_corpus"]["rows"], 1);
    // All three of the anchored pattern's rows.
    assert_eq!(medians["unjudged_idle"]["rows"], 3);

    let patterns = result["patterns"].as_array().unwrap();
    let of = |name: &str| patterns.iter().find(|p| p["name"] == name).unwrap();
    assert_eq!(of("quoted")["dense_kind"], "single-run");
    assert_eq!(of("quoted")["rows"]["find_dense"]["judged"], true);
    assert_eq!(of("literal")["rows"]["find_all"]["judged"], false);
    assert_eq!(of("date")["rows"]["is_match"]["pikevm_work"], "vm");
    assert_eq!(of("date")["rows"]["is_match"]["judged"], false);
    assert!(of("date")["rows"]["find_all"]["pikevm_candidates"].is_null());
    assert_eq!(of("hex-colour")["rows"]["is_match_dense"]["judged"], true);

    assert_eq!(wrongly_judged(&result["patterns"]), Vec::<String>::new());
    let judged: usize = patterns
        .iter()
        .flat_map(|p| p["rows"].as_object().unwrap().values())
        .filter(|r| r["judged"] == true)
        .count();
    assert_eq!(medians["all_searches_workloads"]["rows"], judged);

    let text = report::markdown(&json!({ "mode": "full", "machine": {}, "h1": result }));
    assert!(text.contains("### Not judged"));
    assert!(text.contains(
        "| quoted | prefilter-inexact | single-run | find_dense | vm | 1 | 4096 | true |"
    ));
    assert_eq!(result["vm_fraction_threshold"], 0.5);

    // The negative controls, one for each way a row must not be judged: an
    // exact prefilter, an inexact one with the VM mostly idle, and a sparse
    // text.
    for (name, operation) in [
        ("literal", "is_match_dense"),
        ("hex-colour", "find_all"),
        ("date", "is_match"),
    ] {
        let mut tampered = result["patterns"].clone();
        let patterns = tampered.as_array_mut().unwrap();
        let p = patterns.iter_mut().find(|p| p["name"] == name).unwrap();
        assert_eq!(p["rows"][operation]["judged"], false, "{name}");
        p["rows"][operation]["judged"] = json!(true);
        assert_eq!(
            wrongly_judged(&tampered),
            [format!("\"{name}\" {operation}")]
        );
    }
}

/// An anchored pattern has no prefilter and next to no VM work: idle on every
/// text, so never judged. An unanchored one without a prefilter is VM work.
#[test]
fn an_anchored_pattern_is_idle() {
    let anchored = Pike::new("^abc$").unwrap();
    let unanchored = Pike::new("[a-z]+ing").unwrap();
    let mut texts = vec![
        miss_text(WORKLOAD_CHECK_BYTES),
        hit_text(WORKLOAD_CHECK_BYTES),
    ];
    for &(name, _) in WORKLOADS {
        texts.push(dense_miss_text(name, WORKLOAD_CHECK_BYTES).unwrap());
    }
    for text in &texts {
        let work = |pike: &Pike| pikevm_work(pike.classify(), pike.vm_bytes(text), text.len());
        assert_eq!(work(&anchored), "idle");
        assert_eq!(work(&unanchored), "vm");
    }
    // The negative control: judging such a row is caught.
    let text = &texts[1];
    let judged = json!([{
        "name": "anchored",
        "stratum_reason": "no-prefilter",
        "rows": { "find_all": {
            "judged": true,
            "pikevm_vm_bytes": anchored.vm_bytes(text),
            "bytes": text.len(),
        }},
    }]);
    assert_eq!(wrongly_judged(&judged), ["\"anchored\" find_all"]);
}

/// Each workload's class on its sparse, dense and hit texts. None of them is
/// idle.
#[test]
fn the_class_of_every_workload_is_pinned() {
    let sparse = miss_text(WORKLOAD_CHECK_BYTES);
    let hit = hit_text(WORKLOAD_CHECK_BYTES);
    let actual: Vec<(&str, [&str; 3])> = WORKLOADS
        .iter()
        .map(|&(name, pattern)| {
            let pike = Pike::new(pattern).unwrap();
            let dense = dense_miss_text(name, WORKLOAD_CHECK_BYTES).unwrap();
            let of = |text: &str| pikevm_work(pike.classify(), pike.vm_bytes(text), text.len());
            (name, [of(&sparse), of(&dense), of(&hit)])
        })
        .collect();
    let expected = [
        ("literal", ["scan", "scan", "scan"]),
        ("keywords", ["scan", "scan", "scan"]),
        ("date", ["vm", "vm", "vm"]),
        ("ipv4", ["vm", "vm", "vm"]),
        ("email-like", ["vm", "vm", "vm"]),
        ("hex-colour", ["scan", "vm", "scan"]),
        ("log-captures", ["scan", "vm", "scan"]),
        ("suffix", ["vm", "vm", "vm"]),
        ("quoted", ["scan", "vm", "scan"]),
        ("digits", ["scan", "scan", "scan"]),
    ];
    assert_eq!(actual, expected);
}

/// A result file from before `schema` is rendered as what it measured.
#[test]
fn a_report_without_a_schema_keeps_its_old_sections() {
    let old = json!({ "mode": "full", "machine": {}, "h1": {
        "baseline": BASELINE,
        "headline_texts": ["dense_miss", "hit"],
        "patterns": [{ "name": "literal", "stratum": "scan", "stratum_reason": "prefilter-exact" }],
        "safex_time_over_pikevm": { "scan": { "median": 7.5, "ci_low": null } },
    }});
    let text = report::markdown(&old);
    assert!(text.contains("Scan stratum, not judged"));
    assert!(text.contains("- scan: 7.500 [no CI]"));
    assert!(text.contains("| literal | scan | prefilter-exact |"));
    assert!(!text.contains("### Not judged"));
    assert!(!text.contains("unjudged_scan"));
}

/// Removing a target must preserve the evidence and historical report meaning.
#[test]
fn new_h1_reports_have_no_target_and_old_reports_keep_their_verdict() {
    let medians = ratio_medians(&[PatternRows {
        corpus: false,
        rows: vec![row("find_all", 2.0, "vm", true)],
    }]);
    let current = json!({ "mode": "full", "machine": {}, "h1": {
        "schema": SCHEMA,
        "safex_time_over_pikevm": medians,
    }});
    assert_eq!(
        current["h1"]["safex_time_over_pikevm"]["all_searches"]["median"],
        2.0
    );
    let text = report::markdown(&current);
    assert!(text.contains("No fixed performance target is applied"));
    assert!(text.contains("all_searches: 2.000"));
    assert!(!text.contains("within the 1.5x bar"));

    let historical = json!({ "mode": "full", "machine": {}, "h1": {
        "schema": 2,
        "safex_time_over_pikevm": { "bar": 1.5, "within_bar": false },
    }});
    let old_text = report::markdown(&historical);
    assert!(old_text.contains("within the 1.5x bar: false"));
    assert!(!old_text.contains("No fixed performance target is applied"));
}
