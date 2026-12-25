//! H1, speed. Compile time, then search throughput, then iteration.
//!
//! **Nothing is timed until every engine has given the same matches** on the
//! very text it will be timed on. A pattern that fails that check is listed
//! and left out.

use crate::clock::{measure, Clock, Sampling};
use crate::engines::{agree, bench_options, engines, Engine};
use crate::inputs::{hit_text, miss_text, Rng};
use crate::stats::{bootstrap_median, growth_exponent, Summary};
use safex_regex::CaptureMode;
use safex_vm::ir::{AmbiguityPolicy, MatchPolicy};
use safex_vm::{AmbiguityAnalysis, CheckedPattern};
use serde_json::{json, Value};
use std::hint::black_box;

/// What SafeX is held to, written into the results. Results without this
/// field were measured against a PikeVM with **no** prefilter; their ratios
/// must not be compared or pooled with these.
pub const BASELINE: &str = "regex-pikevm+prefilter";

/// Patterns both SafeX and `regex` express with the same meaning.
pub const WORKLOADS: &[(&str, &str)] = &[
    ("literal", "needle"),
    ("keywords", "Sherlock|Holmes|Watson|Irene|Adler"),
    ("date", r"\d{4}-\d{2}-\d{2}"),
    (
        "ipv4",
        r"(?:(?:25[0-5]|2[0-4][0-9]|1?[0-9]?[0-9])\.){3}(?:25[0-5]|2[0-4][0-9]|1?[0-9]?[0-9])",
    ),
    ("email-like", r"[a-z0-9._+-]+@[a-z0-9-]+\.[a-z]{2,}"),
    ("hex-colour", r"#[0-9a-fA-F]{6}"),
    ("log-captures", r"(ERROR|WARN) ([a-z]+): ([0-9]+)"),
    ("suffix", r"[a-z]+ing"),
    ("quoted", r#""[^"]*""#),
    ("digits", r"[0-9]+"),
];

/// The iteration worst case of the plan: one search is linear, all matches by
/// restarting the search is quadratic.
pub const ITERATION: &str = r".*[^A-Z]|[A-Z]";

/// How big H1 is.
#[derive(Clone, Debug)]
pub struct Config {
    pub sampling: Sampling,
    pub haystack_bytes: usize,
    pub iteration_sizes: Vec<usize>,
    /// Corpus patterns to sample, on top of the workloads.
    pub corpus_patterns: usize,
}

pub(crate) fn summary_json(s: Summary) -> Value {
    json!({
        "n": s.n,
        "median": s.median,
        "ci_low": s.ci.map(|c| c.0),
        "ci_high": s.ci.map(|c| c.1),
    })
}

/// Megabytes per second for `bytes` scanned in a summarised number of
/// nanoseconds. The interval's ends swap, since less time is more throughput.
fn throughput(bytes: usize, ns: Summary) -> Value {
    let rate = |t: f64| bytes as f64 * 1_000.0 / t;
    json!({
        "n": ns.n,
        "median_mb_s": rate(ns.median),
        "ci_low": ns.ci.map(|c| rate(c.1)),
        "ci_high": ns.ci.map(|c| rate(c.0)),
        "median_ns": ns.median,
    })
}

fn time_engine(
    clock: &mut dyn Clock,
    sampling: Sampling,
    engine: &mut dyn Engine,
    miss: &str,
    hit: &str,
) -> Result<(Value, f64, f64, f64), String> {
    let is_match = measure(clock, sampling, &mut || {
        black_box(engine.is_match(black_box(miss))?);
        Ok(())
    })?;
    let find = measure(clock, sampling, &mut || {
        black_box(engine.find(black_box(miss))?);
        Ok(())
    })?;
    let find_all = measure(clock, sampling, &mut || {
        black_box(engine.find_all(black_box(hit))?);
        Ok(())
    })?;
    let value = json!({
        "is_match": throughput(miss.len(), is_match),
        "find": throughput(miss.len(), find),
        "find_all": throughput(hit.len(), find_all),
    });
    Ok((value, is_match.median, find.median, find_all.median))
}

/// Compile time: SafeX under its two policies and with its ambiguity check on
/// and off, against `regex`.
fn compile_times(
    clock: &mut dyn Clock,
    sampling: Sampling,
    pattern: &str,
) -> Result<Value, String> {
    let options = bench_options();
    let time = |clock: &mut dyn Clock, op: &mut dyn FnMut() -> Result<(), String>| {
        measure(clock, sampling, op).map(summary_json)
    };
    let dialect = time(clock, &mut || {
        black_box(safex_regex::compile(pattern, &options).map_err(|_| "refused".to_owned())?);
        Ok(())
    })?;
    let meta = time(clock, &mut || {
        black_box(regex::Regex::new(pattern).map_err(|e| e.to_string())?);
        Ok(())
    })?;
    let pike = time(clock, &mut || {
        black_box(crate::engines::Pike::new(pattern)?);
        Ok(())
    })?;

    // Under leftmost-first the question of ambiguity does not arise, so the
    // check is measured on the same tree under SafeX's own policy.
    // Captures are left out: leftmost-longest with captures must reject an
    // ambiguity, and this measures what the check costs, not what it says.
    let mut without_captures = options;
    without_captures.captures = CaptureMode::Discard;
    let translation =
        safex_regex::translate(pattern, &without_captures).map_err(|_| "refused".to_owned())?;
    let mut tree = translation.pattern;
    tree.policies.match_policy = MatchPolicy::LeftmostLongest;
    tree.policies.ambiguity = AmbiguityPolicy::Report;
    let checked_limits = options.limits;
    let mut unchecked_limits = options.limits;
    unchecked_limits.max_ambiguity_check_steps = 0;

    // The control: the two builds really differ in whether the check ran.
    let analysed = |limits| {
        CheckedPattern::compile(&tree, limits)
            .map(|p| p.ambiguity_analysis().clone())
            .map_err(|e| e.explanation.to_string())
    };
    let with_verdict = match analysed(checked_limits)? {
        AmbiguityAnalysis::Unambiguous => "unambiguous",
        AmbiguityAnalysis::Ambiguous(_) => "ambiguous",
        // A real outcome: the time is then that of giving up.
        AmbiguityAnalysis::NotAnalysed => "not analysed (budget)",
        other => return Err(format!("unexpected verdict: {other:?}")),
    };
    if analysed(unchecked_limits)? != AmbiguityAnalysis::NotAnalysed {
        return Err("the check ran although its budget was zero".to_owned());
    }
    let with_check = time(clock, &mut || {
        black_box(CheckedPattern::compile(&tree, checked_limits).map_err(|_| "refused")?);
        Ok(())
    })?;
    let without_check = time(clock, &mut || {
        black_box(CheckedPattern::compile(&tree, unchecked_limits).map_err(|_| "refused")?);
        Ok(())
    })?;
    Ok(json!({
        "unit": "ns",
        "safex_regex_dialect": dialect,
        "safex_ir_with_ambiguity_check": with_check,
        "safex_ir_without_ambiguity_check": without_check,
        "ambiguity_verdict": with_verdict,
        "regex_meta": meta,
        "regex_pikevm": pike,
    }))
}

/// One pattern: agreement first, then every measurement. Returns the report
/// and, per operation, SafeX's time over the PikeVM's.
fn one(
    clock: &mut dyn Clock,
    config: &Config,
    name: &str,
    pattern: &str,
    miss: &str,
    hit: &str,
    expect_hits: bool,
) -> Result<(Value, [f64; 3]), String> {
    let mut all = engines(pattern)?;
    let missed = agree(&mut all, miss)?;
    let found = agree(&mut all, hit)?;
    // The workloads are built so that a miss scans everything and a hit
    // finds something; otherwise the throughput is of something else.
    if expect_hits && (missed != 0 || found == 0) {
        return Err(format!(
            "workload is not what it claims: {missed} matches on the miss text, {found} on the hit"
        ));
    }
    let mut measured = serde_json::Map::new();
    let mut medians = Vec::new();
    for engine in &mut all {
        let (value, a, b, c) = time_engine(clock, config.sampling, engine.as_mut(), miss, hit)?;
        medians.push((engine.name(), [a, b, c]));
        measured.insert(engine.name().to_owned(), value);
    }
    let of = |wanted: &str| medians.iter().find(|m| m.0 == wanted).map(|m| m.1);
    let (safex, pike) = (of("safex"), of("regex-pikevm"));
    let (Some(safex), Some(pike)) = (safex, pike) else {
        return Err("SafeX and the PikeVM are both needed".to_owned());
    };
    let ratio = [0, 1, 2].map(|i| safex[i] / pike[i]);
    // A prefilter is not to be had for every pattern, so the report says
    // which patterns' baseline had one.
    let prefiltered = crate::engines::Pike::new(pattern)?.has_prefilter();
    let value = json!({
        "name": name,
        "pikevm_prefilter": prefiltered,
        "matches_in_hit_text": found,
        "miss_bytes": miss.len(),
        "hit_bytes": hit.len(),
        "engines": measured,
        "compile": compile_times(clock, config.sampling, pattern)?,
    });
    Ok((value, ratio))
}

/// One engine's measurements of the iteration case.
#[derive(Default)]
struct Row {
    name: &'static str,
    sizes: Vec<Value>,
    one: Vec<(f64, f64)>,
    every: Vec<(f64, f64)>,
}

/// `.*[^A-Z]|[A-Z]` on `AAAA…`: one search and all matches, at growing sizes.
fn iteration(clock: &mut dyn Clock, config: &Config) -> Result<Value, String> {
    let mut all = engines(ITERATION)?;
    let mut rows: Vec<Row> = all
        .iter()
        .map(|e| Row {
            name: e.name(),
            ..Row::default()
        })
        .collect();
    for &n in &config.iteration_sizes {
        let text = "A".repeat(n);
        let count = agree(&mut all, &text)?;
        if count != n {
            return Err(format!("expected {n} matches, found {count}"));
        }
        for (engine, row) in all.iter_mut().zip(&mut rows) {
            let find = measure(clock, config.sampling, &mut || {
                black_box(engine.find(black_box(&text))?);
                Ok(())
            })?;
            let find_all = measure(clock, config.sampling, &mut || {
                black_box(engine.find_all(black_box(&text))?);
                Ok(())
            })?;
            row.sizes.push(json!({
                "n": n,
                "find_ns": summary_json(find),
                "find_all_ns": summary_json(find_all),
            }));
            row.one.push((n as f64, find.median));
            row.every.push((n as f64, find_all.median));
        }
    }
    let engines: Vec<Value> = rows
        .into_iter()
        .map(|row| {
            json!({
                "engine": row.name,
                "sizes": row.sizes,
                "find_growth_exponent": growth_exponent(&row.one),
                "find_all_growth_exponent": growth_exponent(&row.every),
            })
        })
        .collect();
    Ok(json!({ "pattern": ITERATION, "engines": engines }))
}

/// Run H1. `corpus` holds real patterns; those both can express are sampled.
pub fn run(clock: &mut dyn Clock, config: &Config, corpus: &[String]) -> Value {
    let miss = miss_text(config.haystack_bytes);
    let hit = hit_text(config.haystack_bytes);
    let mut patterns = Vec::new();
    let mut failures = Vec::new();
    let mut ratios: [Vec<f64>; 3] = Default::default();
    for &(name, pattern) in WORKLOADS {
        match one(clock, config, name, pattern, &miss, &hit, true) {
            Ok((value, ratio)) => {
                for (all, r) in ratios.iter_mut().zip(ratio) {
                    all.push(r);
                }
                patterns.push(value);
            }
            Err(why) => failures.push(json!({ "name": name, "why": why })),
        }
    }

    // Corpus patterns, in a seeded order. They are untrusted data: compiled by
    // linear-time engines only, and never written to the report.
    let mut order: Vec<usize> = (0..corpus.len()).collect();
    let mut rng = Rng::new(0x5AFE_C0DE);
    for i in (1..order.len()).rev() {
        order.swap(i, rng.below(i + 1));
    }
    let (mut tried, mut not_expressible, mut taken) = (0, 0, 0);
    let mut taken_with_prefilter = 0;
    let mut corpus_failures = Vec::new();
    for index in order {
        if taken == config.corpus_patterns {
            break;
        }
        tried += 1;
        let pattern = &corpus[index];
        // A failed engine passes this test and is then reported by `agree`.
        if pattern.len() > 200 || engines(pattern).is_err() {
            not_expressible += 1;
            continue;
        }
        match one(clock, config, "corpus", pattern, &miss, &hit, false) {
            Ok((value, ratio)) => {
                taken += 1;
                if value["pikevm_prefilter"] == true {
                    taken_with_prefilter += 1;
                }
                for (all, r) in ratios.iter_mut().zip(ratio) {
                    all.push(r);
                }
            }
            // A disagreement or a failed call: counted, with no pattern text.
            Err(why) => corpus_failures.push(json!({ "corpus_index": index, "why": why })),
        }
    }

    let median = |values: &[f64]| bootstrap_median(values, 2_000).map(summary_json);
    let pooled: Vec<f64> = ratios.iter().flatten().copied().collect();
    let verdict = bootstrap_median(&pooled, 2_000).map(|s| s.median <= 1.5);
    json!({
        "baseline": BASELINE,
        "haystack_bytes": config.haystack_bytes,
        "safex_budgets_raised_for_throughput": true,
        "patterns": patterns,
        "failures": failures,
        "corpus": {
            "available": corpus.len(),
            "tried": tried,
            "not_expressible_by_all": not_expressible,
            "measured": taken,
            "measured_with_prefilter": taken_with_prefilter,
            "failures": corpus_failures,
        },
        "safex_time_over_pikevm": {
            "is_match": median(&ratios[0]),
            "find": median(&ratios[1]),
            "find_all": median(&ratios[2]),
            "all_searches": median(&pooled),
            "bar": 1.5,
            "within_bar": verdict,
        },
        "iteration": iteration(clock, config).unwrap_or_else(|why| json!({ "failed": why })),
    })
}
