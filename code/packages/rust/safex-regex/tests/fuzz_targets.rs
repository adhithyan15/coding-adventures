//! # Fuzz targets on the in-repo engine (VER06)
//!
//! Two targets, run by `coding_adventures_test_bootstrap::fuzz`: no nightly
//! compiler and no dependency.
//!
//! - **parser**: any bytes, as either dialect with any flags; `compile_bytes`,
//!   the matches and `explain` must return, never panic. The input is one
//!   choice byte, the flags up to a newline, then the pattern.
//! - **differential**: a pattern the front end accepts must be accepted by
//!   `regex` and find the same first match and groups. The input is
//!   `pattern NUL text`.
//!
//! ## The coverage signal
//!
//! Nothing is instrumented by the compiler, so the targets say what they
//! reached: the parser's branches (through the injected [`Probe`]), the codes
//! of the refusals, the kinds of IR node and who holds them, and which way
//! `explain` went. An input that reaches something new is kept and mutated in
//! turn. A **blind** run is the same engine told nothing, so it mutates only
//! the seeds; the tests check that the signal is worth having.
//!
//! The bounded campaigns run with every build. The long ones are ignored:
//!
//! ```sh
//! cargo test --release -p safex-regex --test fuzz_targets -- --ignored --nocapture
//! ```

use coding_adventures_test_bootstrap::fuzz::{self, CoverageBitmap, FuzzOptions, FuzzOutcome};
use safex_regex::{compile, compile_bytes, explain, ApiMode, CaptureMode, Options, Probe};
use safex_regex::{Rejection, Translation};
use safex_vm::NodeKind;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_INPUT: usize = 256;

/// What one input reached.
#[derive(Debug, Default)]
struct Signal(Mutex<Vec<usize>>);

impl Probe for Signal {
    fn reached(&self, point: u32) {
        // Spread the parser's (area, detail) pairs over the map.
        let spread = point.wrapping_mul(0x9E37_79B1) >> 17;
        self.0
            .lock()
            .expect("no panic holds it")
            .push(spread as usize);
    }
}

impl Signal {
    /// Outcomes live in the upper half, apart from the parser's branches.
    fn outcome(&self, area: usize, detail: usize) {
        self.0
            .lock()
            .expect("no panic holds it")
            .push(0x8000 + area * 1_024 + detail % 1_024);
    }

    fn text(&self, area: usize, name: &str) {
        let hash = name.bytes().fold(0_usize, |h, b| {
            h.wrapping_mul(31).wrapping_add(usize::from(b))
        });
        self.outcome(area, hash);
    }

    fn refusal(&self, rejection: &Rejection) {
        for d in &rejection.diagnostics {
            self.text(0, d.code.as_str());
        }
    }

    /// Each kind of node, under each kind of parent.
    fn tree(&self, translation: &Translation) {
        let nodes = &translation.pattern.nodes;
        let kind = |node: &safex_vm::ir::Node| {
            let name = format!("{:?}", node.kind);
            let end = name.find(|c: char| !c.is_ascii_alphabetic());
            name[..end.unwrap_or(name.len())].to_owned()
        };
        for node in nodes {
            let children = match &node.kind {
                NodeKind::Seq(c) | NodeKind::Choice(c) => c.clone(),
                NodeKind::Repeat { child, .. }
                | NodeKind::Capture { child, .. }
                | NodeKind::Context { child, .. } => vec![*child],
                _ => Vec::new(),
            };
            for child in children {
                self.text(1, &format!("{}>{}", kind(node), kind(&nodes[child.0])));
            }
        }
    }
}

/// A target: judge one input. `Err` is a broken promise.
type Target<'a> = &'a dyn Fn(&[u8], &Signal) -> Result<(), &'static str>;

/// How the parser target drives the front end: injected, so that a test can
/// hand it a broken one.
type Front<'a> = &'a dyn Fn(&[u8], &Options<'_>, &Signal) -> Result<(), &'static str>;

fn parser_target(data: &[u8], signal: &Signal, front: Front<'_>) -> Result<(), &'static str> {
    let Some((&choice, rest)) = data.split_first() else {
        return Ok(());
    };
    let cut = rest.iter().position(|&b| b == b'\n').unwrap_or(0);
    let flags = std::str::from_utf8(&rest[..cut]).unwrap_or("u");
    let pattern = &rest[(cut + 1).min(rest.len())..];
    let mut options = if choice & 1 == 0 {
        Options::rust()
    } else {
        Options::ecmascript("u")
    };
    if choice & 2 != 0 {
        options.flags = flags;
    }
    options.api = match choice >> 2 & 3 {
        0 => ApiMode::FullMatch,
        1 => ApiMode::AtStart,
        _ => ApiMode::Search,
    };
    if choice & 16 != 0 {
        options.captures = CaptureMode::Discard;
    }
    options.limits.max_match_steps = 100_000;
    options.limits.max_vm_workspace_bytes = 1 << 22;
    front(pattern, &options, signal)
}

/// The real front end: everything a host can call.
fn whole_front(pattern: &[u8], options: &Options<'_>, signal: &Signal) -> Result<(), &'static str> {
    let options = Options {
        probe: Some(signal),
        ..*options
    };
    match compile_bytes(pattern, &options) {
        Ok(re) => {
            signal.tree(re.translation());
            let text = String::from_utf8_lossy(pattern);
            let found = re.find(&text);
            let all = re.find_all(&text);
            signal.outcome(2, usize::from(found.is_ok()) * 2 + usize::from(all.is_ok()));
        }
        Err(rejection) => signal.refusal(&rejection),
    }
    if let Ok(pattern) = std::str::from_utf8(pattern) {
        let report = explain(pattern, &options);
        let name = |debug: String| {
            let end = debug.find(|c: char| !c.is_ascii_alphabetic());
            debug[..end.unwrap_or(debug.len())].to_owned()
        };
        let exposure = name(format!("{:?}", report.backtracking));
        let overlap = name(format!("{:?}", report.overlap));
        signal.text(3, &format!("{exposure} {overlap}"));
        for finding in &report.findings {
            signal.text(4, &format!("{} {exposure}", finding.kind.as_str()));
        }
        signal.outcome(
            5,
            usize::from(report.policy_difference.is_some()) * 2
                + usize::from(report.safex_source.is_some()),
        );
        let _ = report.to_string();
    }
    Ok(())
}

/// The first match and its groups, or `None` if the pattern is refused or the
/// engine stops.
type Found = Option<Vec<Option<std::ops::Range<usize>>>>;

/// The side under test in the differential: injected for the same reason.
type Subject<'a> = &'a dyn Fn(&str, &str, &Signal) -> Option<Found>;

/// `None`: nothing to compare. `Some(None)`: no match.
fn ours(pattern: &str, text: &str, signal: &Signal) -> Option<Found> {
    let mut options = Options::rust();
    options.limits.max_match_steps = 1_000_000;
    options.probe = Some(signal);
    let re = match compile(pattern, &options) {
        Ok(re) => re,
        Err(rejection) => {
            signal.refusal(&rejection);
            return None;
        }
    };
    signal.tree(re.translation());
    let found = re.find(text).ok()?;
    Some(found.map(|m| {
        let mut all = vec![Some(m.span)];
        all.extend(m.groups);
        all
    }))
}

fn differential_target(
    data: &[u8],
    signal: &Signal,
    subject: Subject<'_>,
) -> Result<(), &'static str> {
    let Ok(data) = std::str::from_utf8(data) else {
        return Ok(());
    };
    let Some((pattern, text)) = data.split_once('\0') else {
        return Ok(());
    };
    // Long patterns cost `regex` more to build than they teach.
    if pattern.len() > 64 || text.len() > 64 {
        return Ok(());
    }
    let Some(found) = subject(pattern, text, signal) else {
        return Ok(());
    };
    let theirs = match regex::Regex::new(pattern) {
        Ok(theirs) => theirs,
        // `regex` has a size limit of its own.
        Err(regex::Error::CompiledTooBig(_)) => return Ok(()),
        Err(_) => return Err("accepted a pattern regex refuses"),
    };
    let want: Found = theirs
        .captures(text)
        .map(|c| c.iter().map(|g| g.map(|m| m.range())).collect());
    signal.outcome(
        2,
        found
            .as_ref()
            .map_or(0, |g| 1 + 2 * g.iter().flatten().count()),
    );
    if found != want {
        return Err("a different match from regex");
    }
    Ok(())
}

/// What a campaign did.
struct Stats {
    executions: usize,
    edges: usize,
    kept: usize,
    failure: Option<(String, Vec<u8>)>,
}

/// How long a campaign runs.
#[derive(Clone, Copy)]
enum Budget {
    Iterations(usize),
    Time(Duration),
}

/// Run `target` over `seeds`. Guided, the engine sees the signal; blind, it
/// sees only that each seed is a seed.
///
/// The engine has no clock and does not give its corpus back, so a timed run
/// is a series of rounds, each seeded with what the earlier ones kept.
fn campaign(target: Target<'_>, seeds: &[Vec<u8>], budget: Budget, guided: bool) -> Stats {
    let started = Instant::now();
    let mut seen = CoverageBitmap::new();
    let mut kept: Vec<Vec<u8>> = Vec::new();
    let mut executions = 0_usize;
    let mut failure = None;
    let mut round = 0_u64;
    loop {
        let corpus = if guided && !kept.is_empty() {
            kept.clone()
        } else {
            seeds.to_vec()
        };
        let options = FuzzOptions {
            max_iterations: match budget {
                Budget::Iterations(n) => n,
                Budget::Time(_) => 20_000,
            },
            seed: 0x5AFE_F022 + round,
            max_input_len: MAX_INPUT,
            base_energy: 10,
        };
        let mut triaged = 0_usize;
        let report = fuzz::fuzz_target(&corpus, &options, |input, coverage| {
            if matches!(budget, Budget::Time(limit) if started.elapsed() >= limit) {
                return FuzzOutcome::Pass;
            }
            executions += 1;
            if triaged < corpus.len() {
                // Every seed stays in the corpus.
                coverage.record_edge(0xF000 + triaged);
                triaged += 1;
            }
            let signal = Signal::default();
            let began = Instant::now();
            let judged = catch_unwind(AssertUnwindSafe(|| target(input, &signal)));
            let mut new = false;
            for &edge in signal.0.lock().expect("no panic holds it").iter() {
                new |= !seen.has_edge(edge);
                seen.record_edge(edge);
                if guided {
                    coverage.record_edge(edge);
                }
            }
            if new {
                kept.push(input.to_vec());
            }
            let broken = match judged {
                Ok(Ok(())) if began.elapsed() > Duration::from_secs(20) => {
                    return FuzzOutcome::Timeout
                }
                Ok(Ok(())) => return FuzzOutcome::Pass,
                Ok(Err(why)) => why,
                Err(_) => "panic",
            };
            FuzzOutcome::Crash {
                kind: broken.to_owned(),
                frames: Vec::new(),
            }
        });
        if let Some(crash) = report.crashes.first() {
            failure = Some((crash.kind.clone(), crash.minimal_input.clone()));
        } else if report.timeouts > 0 {
            failure = Some(("timeout".to_owned(), Vec::new()));
        }
        round += 1;
        let done = match budget {
            Budget::Iterations(_) => true,
            Budget::Time(limit) => started.elapsed() >= limit,
        };
        if done || failure.is_some() {
            return Stats {
                executions,
                edges: seen.count(),
                kept: kept.len(),
                failure,
            };
        }
    }
}

/// The committed seeds whose names start with `prefix`, in name order.
fn seeds(prefix: &str) -> Vec<Vec<u8>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fuzz_seeds");
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .expect("the seeds are there")
        .map(|e| e.expect("readable").path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix))
        })
        .collect();
    names.sort();
    assert!(names.len() >= 10, "seeds for {prefix}");
    names
        .iter()
        .map(|p| std::fs::read(p).expect("readable"))
        .collect()
}

fn parser(data: &[u8], signal: &Signal) -> Result<(), &'static str> {
    parser_target(data, signal, &whole_front)
}

fn differential(data: &[u8], signal: &Signal) -> Result<(), &'static str> {
    differential_target(data, signal, &ours)
}

/// Print the failure in a form that can be replayed, then stop. The inputs
/// are generated from the committed seeds, so there is nothing private here.
fn must_be_clean(name: &str, stats: &Stats) {
    if let Some((why, input)) = &stats.failure {
        panic!(
            "{name}: {why} on {}",
            String::from_utf8_lossy(input).escape_default()
        );
    }
}

/// Guided and blind, the same number of times each.
fn bounded(name: &str, target: Target<'_>, iterations: usize) {
    let seeds = seeds(name);
    let budget = Budget::Iterations(iterations);
    let guided = campaign(target, &seeds, budget, true);
    must_be_clean(name, &guided);
    let blind = campaign(target, &seeds, budget, false);
    must_be_clean(name, &blind);
    println!(
        "FUZZ | {name} | guided {} runs, {} edges, {} kept | blind {} runs, {} edges",
        guided.executions, guided.edges, guided.kept, blind.executions, blind.edges
    );
    assert!(guided.executions > iterations);
    assert!(
        guided.edges > blind.edges,
        "the signal did not help: {} against {}",
        guided.edges,
        blind.edges
    );
}

#[test]
fn parser_bounded_campaign() {
    bounded("parser", &parser, 16_000);
}

#[test]
fn differential_bounded_campaign() {
    bounded("differential", &differential, 40_000);
}

/// A front end that panics on a repetition must be caught.
#[test]
fn a_sabotaged_front_end_is_caught() {
    let broken = |pattern: &[u8], options: &Options<'_>, signal: &Signal| {
        whole_front(pattern, options, signal)?;
        let repeats = compile_bytes(pattern, options)
            .is_ok_and(|re| format!("{:?}", re.translation().pattern.nodes).contains("Repeat"));
        if repeats && pattern.contains(&b'|') {
            return Err("sabotage: a repetition beside an alternation");
        }
        Ok(())
    };
    let target = |data: &[u8], signal: &Signal| parser_target(data, signal, &broken);
    let stats = campaign(&target, &seeds("parser"), Budget::Iterations(4_000), true);
    let (why, input) = stats.failure.expect("the sabotage is found");
    assert!(why.starts_with("sabotage"), "{why}");
    assert!(input.len() < 64, "minimised to {} bytes", input.len());
}

/// A mapping that loses `^` must disagree with `regex`.
#[test]
fn a_sabotaged_mapping_is_caught() {
    let broken =
        |pattern: &str, text: &str, signal: &Signal| ours(&pattern.replace('^', ""), text, signal);
    let target = |data: &[u8], signal: &Signal| differential_target(data, signal, &broken);
    let stats = campaign(
        &target,
        &seeds("differential"),
        Budget::Iterations(8_000),
        true,
    );
    let (why, _) = stats.failure.expect("the sabotage is found");
    assert_eq!(why, "a different match from regex");
}

/// About ten minutes, guided, with a blind run of the same length beside it.
fn long(name: &str, target: Target<'_>, guided: bool) {
    let budget = Budget::Time(Duration::from_secs(600));
    let stats = campaign(target, &seeds(name), budget, guided);
    println!(
        "LONG | {name} | {} | {} runs, {} edges, {} kept",
        if guided { "guided" } else { "blind" },
        stats.executions,
        stats.edges,
        stats.kept
    );
    must_be_clean(name, &stats);
}

#[test]
#[ignore = "ten minutes"]
fn parser_long_guided() {
    long("parser", &parser, true);
}

#[test]
#[ignore = "ten minutes"]
fn parser_long_blind() {
    long("parser", &parser, false);
}

#[test]
#[ignore = "ten minutes"]
fn differential_long_guided() {
    long("differential", &differential, true);
}

#[test]
#[ignore = "ten minutes"]
fn differential_long_blind() {
    long("differential", &differential, false);
}
