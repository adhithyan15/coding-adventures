//! Fuzz targets for the front end (CWE-20), on the repository's own engine
//! (VER06, `coding_adventures_test_bootstrap::fuzz`). Stable Rust, no
//! libFuzzer.
//!
//! ```text
//!   tests/fuzz_seeds/TARGET/*  ──▶  engine mutates  ──▶  oracle
//!                                        ▲                 │ panic? slow? huge?
//!                                        └── new feature ──┘
//! ```
//!
//! An input is kept for further mutation when it makes the front end do
//! something no earlier input did. What it did is told by
//! `safex_lang::observe`: token and grammar-rule pairs, tree shapes, stages
//! reached, lowering branches and diagnostic codes.
//!
//! ## Running
//!
//! `BUILD` runs the short, bounded campaigns with the other tests. A long one:
//!
//! ```text
//! SAFEX_FUZZ_SECONDS=600 cargo test --release -p safex-lang --test fuzz_targets \
//!     long_ -- --ignored --nocapture
//! ```
//!
//! `SAFEX_FUZZ_OUT=DIR` also writes the inputs a long campaign kept, and
//! `SAFEX_FUZZ_REPLAY=DIR` (test `replay_a_corpus`) counts what a directory of
//! inputs reaches.
//!
//! ## Privacy of reports (VER00 §7.3)
//!
//! A failure is printed as one TAP line holding the target, a closed failure
//! word and a hash. No input byte is in it. (A real defect's panic message,
//! which the standard panic hook prints, may quote the input.)

use coding_adventures_test_bootstrap::fuzz::{
    self, format_tap_failure, CoverageBitmap, FuzzOptions, FuzzOutcome, FuzzReport,
    COVERAGE_MAP_SIZE, FID_FUZZ_OOM, FID_FUZZ_PANIC, FID_FUZZ_TIMEOUT,
};
use safex_lang::{
    compile_pattern, compile_with, explain, explain_with, observe, parse_bytes, print, Diagnostics,
    Lock, MemoryLoader, Modules, Options, Parameters,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// ------------------------------------------------------------ memory meter

thread_local! {
    static HELD: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}

/// Counts what the running thread holds, so that one input's peak is known.
struct Meter;

fn count(by: isize) {
    let _ = HELD.try_with(|held| {
        held.set(held.get() + by);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(held.get())));
    });
}

// SAFETY: every call is passed to the system allocator unchanged; the counters
// are plain thread-local integers and allocate nothing.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count(-(layout.size() as isize));
        System.dealloc(ptr, layout);
    }
}

#[global_allocator]
static METER: Meter = Meter;

/// The most one input may hold at once. The engine cannot stop a target, so
/// this is judged after the input has run.
const MEMORY_LIMIT: isize = 256 << 20;
/// The longest one input may take, judged the same way. Generous: a loaded
/// build machine must not turn a slow input into a failure.
const TIME_LIMIT: Duration = Duration::from_secs(20);

// ----------------------------------------------------------------- targets

/// A target: run the oracle on `data`, and tell `seen` what was reached.
type Target = fn(&[u8], &mut dyn FnMut(&str));

fn codes(e: &Diagnostics, seen: &mut dyn FnMut(&str)) {
    for d in &e.0 {
        seen(&format!("diag:{}", d.code.as_str()));
    }
}

fn in_bounds(e: &Diagnostics, len: usize, source: &str) {
    assert!(!e.0.is_empty());
    for d in &e.0 {
        assert!(
            d.span.start <= d.span.end && d.span.end <= len.max(1),
            "{d:?}"
        );
        let _ = d.render(source);
    }
}

/// Arbitrary bytes as SafeX source. Parse, print and re-parse, compile,
/// explain and run. Nothing may panic, and a diagnostic's span must lie inside
/// the source.
///
/// The VM budgets are lowered so that one input cannot spend seconds in the
/// ambiguity check and starve the fuzzer.
fn parse_source(data: &[u8], seen: &mut dyn FnMut(&str)) {
    let mut options = Options::default();
    options.vm.max_ambiguity_check_steps = 50_000;
    options.vm.max_match_steps = 200_000;
    options.vm.max_ast_nodes = 2_000;
    let source = std::str::from_utf8(data).unwrap_or("");
    observe::features(source, &Modules::none(), &options, seen);
    let file = match parse_bytes(data, &options.source) {
        Ok(file) => file,
        Err(e) => {
            codes(&e, seen);
            return in_bounds(&e, data.len(), source);
        }
    };
    // What parses can be printed, and the print parses. (Equality of the two
    // trees is checked on generated trees, where the one shape the printer
    // cannot write is avoided.)
    let printed = print::file(&file);
    if printed.len() <= options.source.max_source_bytes {
        if let Err(e) = safex_lang::parse(&printed, &options.source) {
            // Only the size limits may differ: printing adds indentation.
            assert!(
                e.0.iter().all(|d| d.code.as_str().starts_with("SFX-LIM")),
                "{e}\n{printed}"
            );
        }
    }
    let mut parameters = Parameters::new();
    for p in &file.parameters {
        parameters.insert(p.text.clone(), "x".into());
    }
    for pattern in file.patterns.iter().take(3) {
        match compile_pattern(pattern, &file.parameters, &parameters, &options) {
            Ok(compiled) => {
                seen("stage:compiled");
                for d in &compiled.warnings {
                    seen(&format!("warning:{}", d.code.as_str()));
                }
                for input in ["", "a", "a=1\n", "#@x y\r\n", source] {
                    let input = input.get(..64).unwrap_or(input);
                    let _ = compiled.is_match(input);
                    let _ = compiled.find(input);
                    let _ = compiled.find_all(input);
                }
            }
            Err(e) => {
                codes(&e, seen);
                in_bounds(&e, data.len(), source);
            }
        }
    }
    if file.patterns.len() <= 3 {
        let _ = explain(source, &parameters, &options);
    }
}

/// A file and a set of modules, all from the fuzzer.
///
/// The input is split at NUL bytes: the first part is the file, and each later
/// part is `name`, a newline, and that module's source. The target compiles
/// the file, and explains it, unpinned and then pinned to the very bytes it
/// was given.
fn parse_modules(data: &[u8], seen: &mut dyn FnMut(&str)) {
    let mut parts = data.split(|&b| b == 0);
    let Some(Ok(source)) = parts.next().map(std::str::from_utf8) else {
        return;
    };
    let mut loader = MemoryLoader::new();
    let mut lock = Lock::current();
    for part in parts.take(80) {
        let mut halves = part.splitn(2, |&b| b == b'\n');
        let (Some(Ok(name)), Some(body)) = (halves.next().map(std::str::from_utf8), halves.next())
        else {
            continue;
        };
        if loader.insert(name, body.to_vec()).is_ok() {
            let _ = lock.pin(name, body);
        }
    }
    // Smaller check budgets, to keep each case quick.
    let mut options = Options::default();
    options.vm.max_ambiguity_check_steps = 20_000;
    options.vm.max_ambiguity_check_bytes = 1 << 20;
    options.vm.max_vm_workspace_bytes = 1 << 20;
    options.vm.max_program_bytes = 1 << 19;
    options.explain.max_ambiguity_check_steps = 100_000;
    let unpinned = Modules::from_loader(&loader);
    observe::features(source, &unpinned, &options, seen);
    for modules in [unpinned, unpinned.pinned(&lock)] {
        match compile_with(source, None, &Parameters::new(), &options, &modules) {
            Ok(pattern) => {
                seen("stage:compiled");
                for d in &pattern.warnings {
                    seen(&format!("warning:{}", d.code.as_str()));
                }
                let _ = pattern.find_all("a1-b2 x");
            }
            Err(e) => codes(&e, seen),
        }
        if let Err(e) = explain_with(source, &Parameters::new(), &options, &modules) {
            codes(&e, seen);
            let _ = e.render(source);
        }
    }
}

/// A panic that skips the panic hook: a planted defect is hit thousands of
/// times, and printing each would bury the report.
fn planted(what: &'static str) -> ! {
    std::panic::resume_unwind(Box::new(what))
}

/// A target with a planted defect: it "crashes" on any lexical refusal, which
/// no seed provokes, so the engine has to find it by mutating.
fn sabotaged(data: &[u8], seen: &mut dyn FnMut(&str)) {
    let source = std::str::from_utf8(data).unwrap_or("");
    let options = Options::default();
    observe::features(source, &Modules::none(), &options, seen);
    if let Err(e) = parse_bytes(data, &options.source) {
        if e.0.iter().any(|d| d.code.as_str().starts_with("SFX-LEX")) {
            planted("planted defect");
        }
    }
}

// ------------------------------------------------------------------ engine

/// A control for the feedback itself: each further byte of a word is a new
/// feature, and the whole word is a planted defect.
fn staircase(data: &[u8], seen: &mut dyn FnMut(&str)) {
    const WORD: &[u8] = b"SFXQ";
    let matched = data.iter().zip(WORD).take_while(|(a, b)| a == b).count();
    seen(&format!("stair:{matched}"));
    if matched == WORD.len() {
        planted("top of the stairs");
    }
}

/// The bitmap position of a feature name (FNV-1a).
fn edge(feature: &str) -> usize {
    let hash = feature.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    (hash % COVERAGE_MAP_SIZE as u64) as usize
}

/// A panic's message without what varies from input to input, so that one
/// defect has one signature.
fn signature_of(payload: &(dyn std::any::Any + Send)) -> String {
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("");
    let end = message.find(['{', '"', '`', '\n']).unwrap_or(message.len());
    message[..end]
        .chars()
        .filter(|c| !c.is_ascii_digit())
        .take(80)
        .collect()
}

/// One input: what happened, and which features it reached.
fn execute(target: Target, data: &[u8]) -> (FuzzOutcome, Vec<usize>, Duration) {
    let mut reached = Vec::new();
    let before = HELD.with(Cell::get);
    PEAK.with(|peak| peak.set(before));
    let started = Instant::now();
    let result = catch_unwind(AssertUnwindSafe(|| {
        target(data, &mut |feature| reached.push(edge(feature)));
    }));
    let took = started.elapsed();
    let outcome = match result {
        Err(payload) => FuzzOutcome::Crash {
            kind: "panic".to_owned(),
            frames: vec![signature_of(payload.as_ref())],
        },
        Ok(()) if PEAK.with(Cell::get) - before > MEMORY_LIMIT => FuzzOutcome::Oom,
        Ok(()) if took > TIME_LIMIT => FuzzOutcome::Timeout,
        Ok(()) => FuzzOutcome::Pass,
    };
    (outcome, reached, took)
}

/// What a campaign found and reached.
struct Campaign {
    iterations: usize,
    timeouts: usize,
    ooms: usize,
    /// TAP lines, one for each distinct failure.
    failures: Vec<String>,
    /// The shortest input of each distinct crash.
    minimal: Vec<(Vec<u8>, usize)>,
    /// Every feature reached, by guided and blind campaigns alike.
    features: CoverageBitmap,
    /// The inputs that reached something first.
    corpus: Vec<Vec<u8>>,
    slowest: Duration,
}

impl Campaign {
    fn new() -> Campaign {
        Campaign {
            iterations: 0,
            timeouts: 0,
            ooms: 0,
            failures: Vec::new(),
            minimal: Vec::new(),
            features: CoverageBitmap::new(),
            corpus: Vec::new(),
            slowest: Duration::ZERO,
        }
    }

    /// Run the engine once over `seeds` and add what it did.
    ///
    /// `guided`: the engine is told the features, and keeps and mutates what
    /// reaches new ones. Otherwise it is **blind**: it is told only enough to
    /// keep every seed, and mutates the seeds for ever. Both are measured the
    /// same way.
    fn run(
        &mut self,
        name: &str,
        target: Target,
        seeds: &[Vec<u8>],
        options: &FuzzOptions,
        guided: bool,
    ) {
        let mut triaged = 0;
        let report: FuzzReport = fuzz::fuzz_target(seeds, options, |input, cov| {
            let (outcome, reached, took) = execute(target, input);
            self.slowest = self.slowest.max(took);
            let (new, _) = self.features.admit_trace(&reached);
            if new {
                self.corpus.push(input.to_vec());
            }
            if guided {
                for &e in &reached {
                    cov.record_edge(e);
                }
            } else if triaged < seeds.len() {
                cov.record_edge(triaged);
            }
            triaged += 1;
            outcome
        });
        self.iterations += report.iterations;
        self.timeouts += report.timeouts;
        self.ooms += report.ooms;
        for crash in report.crashes {
            let line = format_tap_failure(
                self.failures.len() + 1,
                &format!("fuzz/safex-lang/{name}"),
                FID_FUZZ_PANIC,
                &crash.signature,
            );
            let known = format!(":{}]", crash.signature);
            if !self.failures.iter().any(|l| l.ends_with(&known)) {
                self.failures.push(line);
                self.minimal.push((crash.minimal_input, crash.hits));
            }
        }
    }

    fn summary(&self, name: &str) -> String {
        format!(
            "{name}: {} iterations, {} edges, {} kept, {} crashes, {} timeouts, {} ooms, \
             slowest {:?}",
            self.iterations,
            self.features.count(),
            self.corpus.len(),
            self.failures.len(),
            self.timeouts,
            self.ooms,
            self.slowest
        )
    }

    fn assert_clean(&self, name: &str) {
        let mut lines = self.failures.clone();
        for (count, id) in [(self.timeouts, FID_FUZZ_TIMEOUT), (self.ooms, FID_FUZZ_OOM)] {
            if count > 0 {
                let target = format!("fuzz/safex-lang/{name}");
                lines.push(format_tap_failure(lines.len() + 1, &target, id, "0"));
            }
        }
        assert!(
            self.iterations > 0 && lines.is_empty(),
            "{}",
            lines.join("\n")
        );
    }
}

fn files(directory: &Path) -> Vec<Vec<u8>> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(directory)
        .expect("a directory of inputs")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|p| std::fs::read(p).expect("an input"))
        .collect()
}

fn seeds(name: &str) -> Vec<Vec<u8>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fuzz_seeds");
    let found = files(&root.join(name));
    assert!(!found.is_empty());
    found
}

fn options(iterations: usize, seed: u64) -> FuzzOptions {
    FuzzOptions {
        max_iterations: iterations,
        seed,
        max_input_len: 4096,
        base_energy: 10,
    }
}

// --------------------------------------------------------- short campaigns

/// A guided and a blind campaign from the same seeds, seed number and length.
/// Both must be clean, and both counts are printed.
///
/// **On these two targets feedback does not reach more than blind mutation**
/// (measured up to 60,000 iterations): the engine mutates bytes, so a kept
/// mutant is rarely a better starting point than a hand-written seed, and it
/// shares the mutation budget with the seeds. Nothing is asserted about which
/// is ahead. `feedback_reaches_what_blind_mutation_does_not` checks that the
/// feedback path itself works.
fn short(name: &str, target: Target, iterations: usize) {
    let seeds = seeds(name);
    for guided in [true, false] {
        let mut campaign = Campaign::new();
        campaign.run(name, target, &seeds, &options(iterations, 0x5AFE), guided);
        let mode = if guided { "guided" } else { "blind" };
        println!("{}", campaign.summary(&format!("{name} {mode}")));
        campaign.assert_clean(name);
        assert!(campaign.features.count() > 100);
    }
}

#[test]
fn short_campaign_parse_source() {
    short("parse_source", parse_source, 3_000);
}

#[test]
fn short_campaign_parse_modules() {
    short("parse_modules", parse_modules, 1_500);
}

/// The negative control: the planted defect is found, its many hits are one
/// failure, its input is cut down, and the report holds nothing of the input.
#[test]
fn a_planted_defect_is_found_deduplicated_and_minimised() {
    const CANARY: &str = "canarysecret";
    let mut seeds = seeds("parse_source");
    for seed in &mut seeds {
        seed.extend_from_slice(format!("# {CANARY}\n").as_bytes());
    }
    let longest = seeds.iter().map(Vec::len).max().unwrap_or(0);
    let mut campaign = Campaign::new();
    campaign.run("sabotaged", sabotaged, &seeds, &options(1_500, 7), true);
    assert_eq!(campaign.failures.len(), 1, "one defect, one failure");
    let (input, hits) = &campaign.minimal[0];
    assert!(*hits > 1, "{hits} hit: nothing was deduplicated");
    assert!(
        input.len() <= 4 && input.len() < longest,
        "{} bytes left",
        input.len()
    );
    let line = &campaign.failures[0];
    assert!(
        line.starts_with("not ok 1 - fuzz/safex-lang/sabotaged [fuzz-panic:")
            && line.ends_with(']')
            && line.lines().count() == 1,
        "{line}"
    );
    assert!(!line.contains(CANARY));
    println!("planted defect: {hits} hits, {} byte(s) left", input.len());
}

/// The same seed, seed number and length: with the features the engine climbs
/// to the planted defect, and without them it does not.
#[test]
fn feedback_reaches_what_blind_mutation_does_not() {
    let seeds = vec![b"-----".to_vec()];
    let [guided, blind] = [true, false].map(|is_guided| {
        let mut campaign = Campaign::new();
        let mut options = options(400_000, 11);
        options.max_input_len = 16;
        campaign.run("staircase", staircase, &seeds, &options, is_guided);
        campaign
    });
    println!(
        "staircase: guided reached {} steps and found {}, blind {} and {}",
        guided.features.count(),
        guided.failures.len(),
        blind.features.count(),
        blind.failures.len()
    );
    assert_eq!(guided.failures.len(), 1, "guided climbs");
    assert!(blind.failures.is_empty(), "blind does not");
}

// ---------------------------------------------------------- long campaigns

/// Rounds of the engine until the time is up. The engine does not hand back
/// its corpus, so the inputs that reached something seed the next round.
fn long(name: &str, target: Target, guided: bool) {
    let seconds = std::env::var("SAFEX_FUZZ_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(600);
    let initial = seeds(name);
    let mut campaign = Campaign::new();
    let started = Instant::now();
    let mut round = 0;
    while started.elapsed() < Duration::from_secs(seconds) {
        let mut from = initial.clone();
        if guided {
            from.extend(campaign.corpus.iter().cloned());
        }
        campaign.run(name, target, &from, &options(20_000, round), guided);
        round += 1;
    }
    let mode = if guided { "guided" } else { "blind" };
    println!(
        "{} in {:?}, {round} rounds",
        campaign.summary(&format!("{name} {mode}")),
        started.elapsed()
    );
    if let Ok(out) = std::env::var("SAFEX_FUZZ_OUT") {
        let directory = Path::new(&out).join(format!("{name}-{mode}"));
        std::fs::create_dir_all(&directory).expect("the output directory");
        for (i, input) in campaign.corpus.iter().enumerate() {
            std::fs::write(directory.join(format!("{i:05}")), input).expect("write");
        }
    }
    campaign.assert_clean(name);
}

#[test]
#[ignore = "about ten minutes; see the module documentation"]
fn long_parse_source_guided() {
    long("parse_source", parse_source, true);
}

#[test]
#[ignore = "about ten minutes"]
fn long_parse_source_blind() {
    long("parse_source", parse_source, false);
}

#[test]
#[ignore = "about ten minutes"]
fn long_parse_modules_guided() {
    long("parse_modules", parse_modules, true);
}

#[test]
#[ignore = "about ten minutes"]
fn long_parse_modules_blind() {
    long("parse_modules", parse_modules, false);
}

/// What the inputs in `SAFEX_FUZZ_REPLAY` reach: to compare corpora made by
/// different tools, or to re-run one input. The target is chosen by
/// `SAFEX_FUZZ_TARGET`.
#[test]
#[ignore = "needs SAFEX_FUZZ_REPLAY"]
fn replay_a_corpus() {
    let directory = std::env::var("SAFEX_FUZZ_REPLAY").expect("SAFEX_FUZZ_REPLAY");
    let name = std::env::var("SAFEX_FUZZ_TARGET").expect("SAFEX_FUZZ_TARGET");
    let target: Target = match name.as_str() {
        "parse_source" => parse_source,
        "parse_modules" => parse_modules,
        _ => panic!("no such target"),
    };
    let mut reached = BTreeSet::new();
    let mut failed = 0;
    let inputs = files(Path::new(&directory));
    for input in &inputs {
        let (outcome, edges, _) = execute(target, input);
        failed += usize::from(outcome != FuzzOutcome::Pass);
        reached.extend(edges);
    }
    println!(
        "{name}: {} inputs reach {} edges, {failed} failed",
        inputs.len(),
        reached.len()
    );
    assert_eq!(failed, 0);
}
