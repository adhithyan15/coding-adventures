//! H1, speed. Compile time, then search throughput, then iteration.
//!
//! `is_match` and `find` are timed on two texts with no match: a **sparse**
//! one, which for most patterns an engine can scan past without ever starting
//! its machine, and a
//! **dense** one of near misses, which makes it start again and again.
//!
//! One timed operation of one pattern is a **row**. The judged ratio is to
//! compare machine with machine, so each row is classified on its own
//! ([`pikevm_work`]): only rows on the dense and hit texts where the PikeVM
//! runs its VM are judged.
//!
//! **Nothing is timed until every engine has given the same matches** on the
//! very text it will be timed on. A pattern that fails that check is listed
//! and left out.

use crate::clock::{measure, Clock, Sampling};
use crate::engines::{agree, bench_options, engines, Engine, Pike, Prefiltering};
use crate::inputs::{dense_miss_text, hit_text, miss_text, Rng};
use crate::stats::{cluster_bootstrap_median, growth_exponent, Summary};
use safex_regex::CaptureMode;
use safex_vm::ir::{AmbiguityPolicy, MatchPolicy};
use safex_vm::{AmbiguityAnalysis, CheckedPattern};
use serde_json::{json, Value};
use std::hint::black_box;

/// What SafeX is held to, written into the results. Results without this
/// field were measured against a PikeVM with **no** prefilter; their ratios
/// must not be compared or pooled with these.
pub const BASELINE: &str = "regex-pikevm+prefilter";

/// The layout of the `h1` results. Schema 2 judges row by row; results
/// without the field judged whole patterns or texts.
pub const SCHEMA: u64 = 2;

/// The share of a text's bytes the PikeVM must spend in its VM for a row to
/// compare machine with machine. If it runs the VM on a fraction `f`, a SafeX
/// with an equally fast machine and no skip shows a ratio of about `1/f`, so
/// it is `f` that is judged. Written into the results.
pub const VM_FRACTION_THRESHOLD: f64 = 0.5;

/// The texts the judged ratio is taken over, written into the results:
/// `is_match` and `find` on the dense miss text, `find_all` on the hit text.
/// Results without this field judged the sparse miss text instead.
pub const HEADLINE_TEXTS: [&str; 2] = ["dense_miss", "hit"];

/// The timed operations. A workload has all five; a corpus pattern, for which
/// there is no dense miss text, has the first three.
const OPERATIONS: [&str; 5] = [
    "is_match",
    "find",
    "find_all",
    "is_match_dense",
    "find_dense",
];

/// Which of [`OPERATIONS`] are timed on a headline text, and so may be judged.
const HEADLINE: [usize; 3] = [2, 3, 4];

/// What a pattern's prefilter is like, as two names for the results.
///
/// `"scan"`: the prefilter reports only real matches, so on any text with no
/// match the PikeVM never runs its machine; every row of the pattern is classed
/// a scan.
/// `"headline"`: its rows are classified one by one ([`pikevm_work`]), and
/// may be judged.
///
/// It is decided from the pattern, not from a list of names, and applies to
/// workloads and corpus patterns alike.
pub fn stratum(pike: &Pike) -> (&'static str, &'static str) {
    match pike.classify() {
        Prefiltering::Exact => ("scan", "prefilter-exact"),
        Prefiltering::Inexact => ("headline", "prefilter-inexact"),
        Prefiltering::Absent => ("headline", "no-prefilter"),
    }
}

/// How a workload's dense miss text makes the machines work.
///
/// `"single-run"`: `quoted` matches any two quotes, so its text has one, and
/// the machines step from there to the end: sustained stepping, no restarts.
/// `"no-start"`: a digit is a match, so the `digits` text has none.
/// `"restarts"`: near misses, one after another.
///
/// It is a label only: no row is classified by it.
pub fn dense_kind(workload: &str) -> &'static str {
    match workload {
        "quoted" => "single-run",
        "digits" => "no-start",
        _ => "restarts",
    }
}

/// What the PikeVM mostly does on a text of `bytes` bytes of which it steps
/// `vm_bytes` with its VM ([`Pike::vm_bytes`]): `"vm"`, `"scan"` or `"idle"`.
/// Only `vm` rows can be judged.
///
/// | prefilter | VM bytes           | work   |
/// |-----------|--------------------|--------|
/// | exact     | (not consulted)    | `scan` |
/// | any other | half or more       | `vm`   |
/// | inexact   | under half of them | `scan` |
/// | none      | under half of them | `idle` |
///
/// `idle` is the anchored pattern: `^abc$` has no prefilter in use, and the
/// PikeVM gives up within a few bytes. There is neither a VM nor a scan to
/// compare with.
///
/// The number of places the prefilter reports would not do. `r\d` has one at
/// every `r` of English-like text, but each is over a byte later: a scan. A
/// place every 40 bytes that starts a 30-byte run is three quarters VM.
pub fn pikevm_work(prefiltering: Prefiltering, vm_bytes: usize, bytes: usize) -> &'static str {
    let busy = vm_bytes as f64 >= VM_FRACTION_THRESHOLD * bytes as f64;
    match prefiltering {
        Prefiltering::Exact => "scan",
        _ if busy => "vm",
        Prefiltering::Inexact => "scan",
        Prefiltering::Absent => "idle",
    }
}

/// One timed operation of one pattern.
#[derive(Clone, Debug)]
pub struct Row {
    /// One of the five operation names.
    pub operation: &'static str,
    /// SafeX's time over the PikeVM's.
    pub ratio: f64,
    /// From [`pikevm_work`].
    pub pikevm_work: &'static str,
    /// Counted against the bar: on a headline text, and `vm`.
    pub judged: bool,
}

/// The rows of one pattern: the unit the bootstrap resamples.
#[derive(Clone, Debug)]
pub struct PatternRows {
    pub corpus: bool,
    pub rows: Vec<Row>,
}

/// The median ratio over the rows `wanted` picks, with what it covers written
/// beside it. `null` if it picks none.
fn median_of(patterns: &[PatternRows], covers: &str, wanted: &dyn Fn(bool, &Row) -> bool) -> Value {
    let clusters: Vec<Vec<f64>> = patterns
        .iter()
        .map(|p| {
            p.rows
                .iter()
                .filter(|r| wanted(p.corpus, r))
                .map(|r| r.ratio)
                .collect()
        })
        .collect();
    let Some(summary) = cluster_bootstrap_median(&clusters, 2_000) else {
        return Value::Null;
    };
    let mut value = summary_json(summary);
    value["rows"] = json!(summary.n);
    value["patterns"] = json!(clusters.iter().filter(|c| !c.is_empty()).count());
    value["covers"] = json!(covers);
    value
}

/// `h1.safex_time_over_pikevm`: the judged medians, pooled and apart, the
/// unjudged ones, and the verdict, which is on the pooled judged median.
pub fn ratio_medians(patterns: &[PatternRows]) -> Value {
    let mut out = serde_json::Map::new();
    for &index in &HEADLINE {
        let operation = OPERATIONS[index];
        let covers = format!("judged {operation} rows");
        let median = median_of(patterns, &covers, &|_, r| {
            r.judged && r.operation == operation
        });
        out.insert(operation.to_owned(), median);
    }
    let all = median_of(patterns, "all judged rows", &|_, r| r.judged);
    let verdict = all["median"].as_f64().map(|m| m <= 1.5);
    out.insert("all_searches".to_owned(), all);
    out.insert(
        "all_searches_workloads".to_owned(),
        median_of(patterns, "judged rows of workloads", &|corpus, r| {
            r.judged && !corpus
        }),
    );
    out.insert(
        "all_searches_corpus".to_owned(),
        median_of(patterns, "judged rows of corpus patterns", &|corpus, r| {
            r.judged && corpus
        }),
    );
    out.insert(
        "unjudged_scan".to_owned(),
        median_of(patterns, "unjudged rows where the PikeVM scans", &|_, r| {
            !r.judged && r.pikevm_work == "scan"
        }),
    );
    out.insert(
        "unjudged_sparse_vm".to_owned(),
        median_of(
            patterns,
            "sparse-text rows where the PikeVM runs its VM, unjudged",
            &|_, r| !r.judged && r.pikevm_work == "vm",
        ),
    );
    // Kept apart so that what SafeX costs where the PikeVM stops at once,
    // as on anchored patterns, is seen.
    out.insert(
        "unjudged_idle".to_owned(),
        median_of(
            patterns,
            "unjudged rows where the PikeVM gives up early",
            &|_, r| !r.judged && r.pikevm_work == "idle",
        ),
    );
    out.insert("bar".to_owned(), json!(1.5));
    out.insert("within_bar".to_owned(), json!(verdict));
    Value::Object(out)
}

/// The texts one pattern is timed on.
struct Texts<'a> {
    /// No match: the sparse [`miss_text`].
    miss: &'a str,
    /// No match, but near misses throughout. Only the workloads have one.
    dense: Option<&'a str>,
    /// With matches, for `find_all`.
    hit: &'a str,
}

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

/// Times one engine. Returns the report and the median times in the order of
/// [`OPERATIONS`].
fn time_engine(
    clock: &mut dyn Clock,
    sampling: Sampling,
    engine: &mut dyn Engine,
    texts: &Texts<'_>,
) -> Result<(Value, Vec<f64>), String> {
    let mut value = serde_json::Map::new();
    let mut medians = Vec::new();
    let mut record = |operation: &str, bytes: usize, ns: Summary| {
        value.insert(operation.to_owned(), throughput(bytes, ns));
        medians.push(ns.median);
    };
    let Texts { miss, dense, hit } = *texts;
    let is_match = measure(clock, sampling, &mut || {
        black_box(engine.is_match(black_box(miss))?);
        Ok(())
    })?;
    record(OPERATIONS[0], miss.len(), is_match);
    let find = measure(clock, sampling, &mut || {
        black_box(engine.find(black_box(miss))?);
        Ok(())
    })?;
    record(OPERATIONS[1], miss.len(), find);
    let find_all = measure(clock, sampling, &mut || {
        black_box(engine.find_all(black_box(hit))?);
        Ok(())
    })?;
    record(OPERATIONS[2], hit.len(), find_all);
    if let Some(dense) = dense {
        let is_match = measure(clock, sampling, &mut || {
            black_box(engine.is_match(black_box(dense))?);
            Ok(())
        })?;
        record(OPERATIONS[3], dense.len(), is_match);
        let find = measure(clock, sampling, &mut || {
            black_box(engine.find(black_box(dense))?);
            Ok(())
        })?;
        record(OPERATIONS[4], dense.len(), find);
    }
    Ok((Value::Object(value), medians))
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
        black_box(Pike::new(pattern)?);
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

/// Whether SafeX's search of `pattern` skips ahead to the characters a match
/// can start with. The answer belongs beside `pikevm_prefilter`, so that a
/// ratio says which of the two sides could skip.
///
/// SafeX has no such skip yet, and no way to ask. This returns `None`, written
/// as `null`, until it does; it will then call SafeX's own API.
fn safex_start_skip(pattern: &str) -> Option<bool> {
    let _ = pattern;
    None
}

/// One pattern: agreement first, then every measurement. Returns the report
/// and its rows, in the order of [`OPERATIONS`]. A pattern with a dense miss text is a workload, whose texts must
/// be what they claim.
fn one(
    clock: &mut dyn Clock,
    config: &Config,
    name: &str,
    pattern: &str,
    texts: &Texts<'_>,
) -> Result<(Value, Vec<Row>), String> {
    let mut all = engines(pattern)?;
    let missed = agree(&mut all, texts.miss)?;
    let found = agree(&mut all, texts.hit)?;
    let expect_hits = texts.dense.is_some();
    if let Some(dense) = texts.dense {
        let matched = agree(&mut all, dense)?;
        if matched != 0 {
            return Err(format!(
                "workload is not what it claims: {matched} matches on the dense miss text"
            ));
        }
    }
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
        let (value, times) = time_engine(clock, config.sampling, engine.as_mut(), texts)?;
        medians.push((engine.name(), times));
        measured.insert(engine.name().to_owned(), value);
    }
    let of = |wanted: &str| medians.iter().find(|m| m.0 == wanted).map(|m| &m.1);
    let (safex, pike) = (of("safex"), of("regex-pikevm"));
    let (Some(safex), Some(pike)) = (safex, pike) else {
        return Err("SafeX and the PikeVM are both needed".to_owned());
    };
    // A prefilter is not to be had for every pattern, so the report says
    // which patterns' baseline had one.
    let baseline = Pike::new(pattern)?;
    let prefiltered = baseline.has_prefilter();
    let prefiltering = baseline.classify();
    let (stratum, stratum_reason) = stratum(&baseline);
    let kind = texts.dense.map(|_| dense_kind(name));
    let mut rows = Vec::new();
    let mut row_values = serde_json::Map::new();
    for (index, (s, p)) in safex.iter().zip(pike).enumerate() {
        let text = match (index, texts.dense) {
            (0 | 1, _) => texts.miss,
            (3 | 4, Some(dense)) => dense,
            _ => texts.hit,
        };
        let candidates = baseline.candidates(text);
        let vm_bytes = baseline.vm_bytes(text);
        let work = pikevm_work(prefiltering, vm_bytes, text.len());
        let row = Row {
            operation: OPERATIONS[index],
            ratio: s / p,
            pikevm_work: work,
            judged: HEADLINE.contains(&index) && work == "vm",
        };
        row_values.insert(
            row.operation.to_owned(),
            json!({
                "judged": row.judged,
                "pikevm_work": work,
                // `null`, not 0, where there is no prefilter to report any.
                "pikevm_candidates": prefiltered.then_some(candidates),
                "pikevm_vm_bytes": vm_bytes,
                "bytes": text.len(),
                "safex_over_pikevm": row.ratio,
            }),
        );
        rows.push(row);
    }
    let value = json!({
        "name": name,
        "pikevm_prefilter": prefiltered,
        "stratum": stratum,
        "stratum_reason": stratum_reason,
        "dense_kind": kind,
        "rows": row_values,
        "safex_start_skip": safex_start_skip(pattern),
        "matches_in_hit_text": found,
        "miss_bytes": texts.miss.len(),
        "dense_miss_bytes": texts.dense.map(str::len),
        "hit_bytes": texts.hit.len(),
        "engines": measured,
        "compile": compile_times(clock, config.sampling, pattern)?,
    });
    Ok((value, rows))
}

/// One engine's measurements of the iteration case.
#[derive(Default)]
struct IterationRow {
    name: &'static str,
    sizes: Vec<Value>,
    one: Vec<(f64, f64)>,
    every: Vec<(f64, f64)>,
}

/// `.*[^A-Z]|[A-Z]` on `AAAA…`: one search and all matches, at growing sizes.
fn iteration(clock: &mut dyn Clock, config: &Config) -> Result<Value, String> {
    let mut all = engines(ITERATION)?;
    let mut rows: Vec<IterationRow> = all
        .iter()
        .map(|e| IterationRow {
            name: e.name(),
            ..IterationRow::default()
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
    let mut judging = Vec::new();
    for &(name, pattern) in WORKLOADS {
        let Some(dense) = dense_miss_text(name, config.haystack_bytes) else {
            failures.push(json!({ "name": name, "why": "no dense miss text" }));
            continue;
        };
        let texts = Texts {
            miss: &miss,
            dense: Some(&dense),
            hit: &hit,
        };
        match one(clock, config, name, pattern, &texts) {
            Ok((value, rows)) => {
                judging.push(PatternRows {
                    corpus: false,
                    rows,
                });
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
    let (mut rows_judged, mut rows_scan, mut rows_idle) = (0, 0, 0);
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
        // No dense miss text can be built for an arbitrary pattern, so a
        // corpus pattern adds only `find_all` to the judged ratio.
        let texts = Texts {
            miss: &miss,
            dense: None,
            hit: &hit,
        };
        match one(clock, config, "corpus", pattern, &texts) {
            Ok((value, rows)) => {
                taken += 1;
                if value["pikevm_prefilter"] == true {
                    taken_with_prefilter += 1;
                }
                // Of the rows on a headline text: `find_all` alone.
                rows_judged += rows.iter().filter(|r| r.judged).count();
                let dropped = |work: &str| {
                    rows.iter()
                        .filter(|r| r.operation == "find_all" && r.pikevm_work == work)
                        .count()
                };
                rows_scan += dropped("scan");
                rows_idle += dropped("idle");
                judging.push(PatternRows { corpus: true, rows });
            }
            // A disagreement or a failed call: counted, with no pattern text.
            Err(why) => corpus_failures.push(json!({ "corpus_index": index, "why": why })),
        }
    }

    let over_pikevm = ratio_medians(&judging);
    json!({
        "schema": SCHEMA,
        "vm_fraction_threshold": VM_FRACTION_THRESHOLD,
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
            "rows_judged": rows_judged,
            "rows_dropped_as_scan": rows_scan,
            "rows_dropped_as_idle": rows_idle,
            "failures": corpus_failures,
        },
        "headline_texts": HEADLINE_TEXTS,
        "safex_time_over_pikevm": over_pikevm,
        "iteration": iteration(clock, config).unwrap_or_else(|why| json!({ "failed": why })),
    })
}
