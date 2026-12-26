//! Fuzz targets for the front end (CWE-20), on the repository's own engine
//! (VER06, `coding_adventures_test_bootstrap::fuzz`). Stable Rust, no
//! libFuzzer.
//!
//! ```text
//!   tests/fuzz_seeds/TARGET/*  ──▶  engine mutates  ──▶  oracle
//!                                        ▲                 │ panic? too much work? huge?
//!                                        └── new feature ──┘
//! ```
//!
//! An input is kept for further mutation when it makes the front end do
//! something no earlier input did. What it did is told by
//! `safex_lang::observe`: token and grammar-rule pairs, tree shapes, stages
//! reached, lowering branches and diagnostic codes.
//!
//! "Too much work" is never a time: it is too many bytes asked of the
//! allocator, or more steps counted than the source's size allows
//! (`tests/support/work.rs`). A loop that does neither is not measured; the
//! campaigns that run with the tests have a watchdog that fails if they never
//! end.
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
//! `SAFEX_FUZZ_OUT=DIR` also writes the inputs a long campaign kept. To count
//! what a directory of inputs reaches, or to re-run one input, use the
//! `replay_corpus` example (`examples/replay_corpus.rs`). It is not a test,
//! since it needs to be told which directory.
//!
//! The targets themselves are in `tests/fuzz_support/targets.rs`.
//!
//! ## Privacy of reports (VER00 §7.3)
//!
//! A failure is printed as one TAP line holding the target, a closed failure
//! word and a hash. No input byte is in it. (A real defect's panic message,
//! which the standard panic hook prints, may quote the input.)

#[path = "fuzz_support/targets.rs"]
mod targets;

use coding_adventures_test_bootstrap::fuzz::{
    self, format_tap_failure, CoverageBitmap, FuzzOptions, FuzzOutcome, FuzzReport, FID_FUZZ_OOM,
    FID_FUZZ_PANIC, FID_FUZZ_TIMEOUT,
};
use safex_lang::{observe, parse_bytes, Modules, Options};
use std::path::Path;
use std::time::{Duration, Instant};
use targets::{execute, files, parse_modules, parse_source, work, Target};

// ----------------------------------------------------------- the control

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

fn seeds(name: &str) -> Vec<Vec<u8>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fuzz_seeds");
    let found = files(&root.join(name)).expect("seed files");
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
    work::watched(|| {
        short("parse_source", parse_source, 3_000);
    });
}

#[test]
fn short_campaign_parse_modules() {
    work::watched(|| {
        short("parse_modules", parse_modules, 1_500);
    });
}

/// The negative control: the planted defect is found, its many hits are one
/// failure, its input is cut down, and the report holds nothing of the input.
#[test]
fn a_planted_defect_is_found_deduplicated_and_minimised() {
    work::watched(|| {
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
    });
}

/// The negative control for the work limit: a target that holds little and
/// asks for much, over and over, is a timeout. One that does not is a pass.
#[test]
fn a_target_that_does_too_much_work_is_a_timeout() {
    work::watched(|| {
        fn busy(data: &[u8], _: &mut dyn FnMut(&str)) {
            const CHUNK: usize = 64 << 20;
            for _ in 0..data.len() {
                // Never written to, so it costs address space and no time.
                std::hint::black_box(Vec::<u8>::with_capacity(CHUNK));
            }
        }
        let over = (targets::WORK_LIMIT >> 26) as usize + 1;
        assert_eq!(execute(busy, &vec![0; over]).0, FuzzOutcome::Timeout);
        assert_eq!(execute(busy, &[0]).0, FuzzOutcome::Pass);
    });
}

/// The negative control for the step bound: a target that allocates next to
/// nothing by the meter's measure but counts too many steps is a timeout.
#[test]
fn a_target_that_takes_too_many_steps_is_a_timeout() {
    work::watched(|| {
        fn scans(data: &[u8], _: &mut dyn FnMut(&str)) {
            let source = format!("#{}", "c".repeat(60_000));
            for _ in 0..data.len() {
                let _ = parse_bytes(source.as_bytes(), &Options::default().source);
            }
        }
        assert_eq!(execute(scans, &[0; 64]).0, FuzzOutcome::Timeout);
        assert_eq!(execute(scans, &[0]).0, FuzzOutcome::Pass);
    });
}

/// The same seed, seed number and length: with the features the engine climbs
/// to the planted defect, and without them it does not.
#[test]
fn feedback_reaches_what_blind_mutation_does_not() {
    work::watched(|| {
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
    });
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

/// What `replay_corpus` reads: small regular files and nothing else. A link
/// could name a device that never ends, or a file outside the directory.
#[cfg(unix)]
#[test]
fn a_replay_reads_only_small_regular_files() {
    let directory = std::env::temp_dir().join(format!("safex-replay-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir(&directory).expect("a scratch directory");
    let good = directory.join("good");
    std::fs::write(&good, "pattern p:").expect("an input");
    assert_eq!(files(&directory).map(|f| f.len()), Ok(1));

    let odd = directory.join("odd");
    std::os::unix::fs::symlink("good", &odd).expect("a link");
    assert!(files(&directory).is_err(), "a link was followed");
    std::fs::remove_file(&odd).expect("removed");

    std::fs::create_dir(&odd).expect("a directory");
    assert!(files(&directory).is_err(), "a directory was accepted");
    std::fs::remove_dir(&odd).expect("removed");

    std::fs::write(&odd, vec![b'a'; targets::MAX_INPUT + 1]).expect("a big input");
    assert!(files(&directory).is_err(), "too much was read");
    std::fs::remove_dir_all(&directory).expect("cleaned up");
}

/// `O_NONBLOCK`, as each system numbers it.
#[cfg(target_os = "macos")]
const O_NONBLOCK: i32 = 0x0004;
#[cfg(all(
    target_os = "linux",
    any(
        target_arch = "x86",
        target_arch = "x86_64",
        target_arch = "riscv64",
        target_arch = "arm",
        target_arch = "aarch64"
    )
))]
const O_NONBLOCK: i32 = 0o4_000;

/// The status flags an open file holds: `fcntl(fd, F_GETFL)`.
#[cfg(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(
            target_arch = "x86",
            target_arch = "x86_64",
            target_arch = "riscv64",
            target_arch = "arm",
            target_arch = "aarch64"
        )
    )
))]
fn status_flags(file: &std::fs::File) -> i32 {
    use std::os::fd::AsRawFd;
    extern "C" {
        fn fcntl(fd: i32, command: i32, ...) -> i32;
    }
    const F_GETFL: i32 = 3;
    // SAFETY: the descriptor is open for as long as `file` is borrowed, and
    // `F_GETFL` takes no further argument and changes nothing.
    let flags = unsafe { fcntl(file.as_raw_fd(), F_GETFL) };
    assert!(flags >= 0, "fcntl failed");
    flags
}

/// The name is asked before it is opened, and may be swapped in between
/// (CWE-367). So the open itself refuses a link, and never waits for the
/// writer of a pipe.
#[cfg(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(
            target_arch = "x86",
            target_arch = "x86_64",
            target_arch = "riscv64",
            target_arch = "arm",
            target_arch = "aarch64"
        )
    )
))]
#[test]
fn a_swapped_name_is_refused_by_the_open_itself() {
    let directory = std::env::temp_dir().join(format!("safex-swap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir(&directory).expect("a scratch directory");
    let good = directory.join("good");
    std::fs::write(&good, "pattern p:").expect("an input");
    let opened = targets::open_regular(&good).expect("a regular file");
    // The flag is asked of what was opened, and asked first: without it the
    // open of the pipe below would wait for ever, and no clock is needed to
    // say so.
    assert_ne!(
        status_flags(&opened) & O_NONBLOCK,
        0,
        "the open would wait for the writer of a pipe"
    );

    let link = directory.join("link");
    std::os::unix::fs::symlink("good", &link).expect("a link");
    let followed = targets::open_regular(&link).is_ok();

    let pipe = directory.join("pipe");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.expect("mkfifo runs").success());
    let pipe_refused = targets::open_regular(&pipe).is_err();

    std::fs::remove_dir_all(&directory).expect("cleaned up");
    assert!(!followed, "a link was followed");
    assert!(pipe_refused, "a pipe was accepted");
}
