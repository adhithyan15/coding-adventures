//! # One fuzz target for each built-in (CWE-20, CWE-185)
//!
//! On the repository's own engine (VER06,
//! `coding_adventures_test_bootstrap::fuzz`), stable Rust, no libFuzzer.
//!
//! ```text
//!   tests/fuzz_seeds/NAME/* ──▶ engine mutates ──▶ built-in  vs  oracle
//!                                    ▲              │ differ? panic? slow?
//!                                    └─ new feature ┘
//! ```
//!
//! Each input is judged three ways:
//! - validation (`whole text`) must answer as the hand-written oracle does;
//! - every match a search reports must itself be accepted by the oracle;
//! - no budget may run out, and nothing may panic.
//!
//! The **features** are only what the target can see from outside: the answer,
//! and the sizes of the VM's metered steps, live threads and matches. There is
//! no code coverage, so this is a weak guide (SAFEX plan, engine gaps), and
//! nothing here claims the guidance helps.
//!
//! `BUILD` runs the short campaigns. The long ones are `#[ignore]`, run 30
//! seconds each unless told otherwise:
//!
//! ```text
//! SAFEX_FUZZ_SECONDS=600 cargo test --release -p safex-std --test fuzz_targets \
//!     long_ -- --ignored --nocapture
//! ```
//!
//! A failure is printed as a TAP line holding the target, a closed word and a
//! hash (VER00 §7.3). The inputs are at most 4,096 bytes.

mod support;

use coding_adventures_test_bootstrap::fuzz::{
    self, format_tap_failure, CoverageBitmap, FuzzOptions, FuzzOutcome, COVERAGE_MAP_SIZE,
    FID_FUZZ_PANIC,
};
use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use support::{oracles, search, whole, CompiledPattern};

type Oracle = fn(&str) -> bool;

/// The longest one input may take. Generous: a loaded build machine must not
/// turn a slow input into a failure.
const TIME_LIMIT: Duration = Duration::from_secs(20);

thread_local! {
    static PATTERNS: RefCell<BTreeMap<String, Rc<(CompiledPattern, CompiledPattern)>>> =
        const { RefCell::new(BTreeMap::new()) };
}

fn patterns(name: &str) -> Rc<(CompiledPattern, CompiledPattern)> {
    PATTERNS.with_borrow_mut(|built| {
        built
            .entry(name.to_owned())
            .or_insert_with(|| Rc::new((whole(name), search(name))))
            .clone()
    })
}

fn bucket(n: u64) -> u32 {
    u64::BITS - n.leading_zeros()
}

/// Judge one input, telling `seen` what it reached. A difference is returned,
/// not panicked, so that a planted one does not print thousands of reports.
fn judge(
    name: &str,
    oracle: Oracle,
    data: &[u8],
    seen: &mut dyn FnMut((u8, u32, u32)),
) -> Result<(), &'static str> {
    let text = String::from_utf8_lossy(data);
    let built = patterns(name);
    let (found, usage) = built
        .0
        .checked
        .is_match_with_usage(&text)
        .expect("a budget ran out");
    if found != oracle(&text) {
        return Err("the built-in and the oracle differ");
    }
    seen((0, u32::from(found), bucket(usage.steps)));
    seen((
        1,
        bucket(usage.peak_threads as u64),
        bucket(text.len() as u64),
    ));
    let (matches, usage) = built
        .1
        .checked
        .find_all_with_usage(&text)
        .expect("a budget ran out");
    for m in &matches {
        if !oracle(&text[m.span.clone()]) {
            return Err("a search match is not of the form");
        }
        seen((2, bucket(m.span.len() as u64), u32::from(found)));
    }
    seen((3, matches.len() as u32, bucket(usage.steps)));
    Ok(())
}

struct Campaign {
    iterations: usize,
    features: CoverageBitmap,
    corpus: Vec<Vec<u8>>,
    failures: Vec<String>,
    accepted: usize,
}

impl Campaign {
    fn new() -> Campaign {
        Campaign {
            iterations: 0,
            features: CoverageBitmap::new(),
            corpus: Vec::new(),
            failures: Vec::new(),
            accepted: 0,
        }
    }

    fn run(&mut self, name: &str, oracle: Oracle, seeds: &[Vec<u8>], options: &FuzzOptions) {
        let report = fuzz::fuzz_target(seeds, options, |input, coverage| {
            let mut reached = Vec::new();
            let mut accepted = false;
            let started = Instant::now();
            let result = catch_unwind(AssertUnwindSafe(|| {
                judge(name, oracle, input, &mut |feature| {
                    accepted |= feature.0 == 0 && feature.1 == 1;
                    let mut hash = DefaultHasher::new();
                    feature.hash(&mut hash);
                    reached.push(hash.finish() as usize % COVERAGE_MAP_SIZE);
                })
            }));
            self.accepted += usize::from(accepted);
            if self.features.admit_trace(&reached).0 {
                self.corpus.push(input.to_vec());
            }
            for edge in reached {
                coverage.record_edge(edge);
            }
            let crash = |word: &str| FuzzOutcome::Crash {
                kind: "panic".to_owned(),
                frames: vec![word.to_owned()],
            };
            match result {
                Err(_) => crash("panic"),
                Ok(Err(difference)) => crash(difference),
                Ok(Ok(())) if started.elapsed() > TIME_LIMIT => FuzzOutcome::Timeout,
                Ok(Ok(())) => FuzzOutcome::Pass,
            }
        });
        self.iterations += report.iterations;
        for crash in report.crashes {
            self.failures.push(format_tap_failure(
                self.failures.len() + 1,
                &format!("fuzz/safex-std/{name}"),
                FID_FUZZ_PANIC,
                &crash.signature,
            ));
        }
        assert_eq!((report.timeouts, report.ooms), (0, 0), "{name}");
    }

    fn summary(&self, name: &str) -> String {
        format!(
            "{name}: {} iterations, {} features, {} kept, {} accepted, {} failures",
            self.iterations,
            self.features.count(),
            self.corpus.len(),
            self.accepted,
            self.failures.len()
        )
    }
}

/// A capture-free variant starts from the seeds of the built-in it is named
/// after.
fn seeds(name: &str) -> Vec<Vec<u8>> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fuzz_seeds")
        .join(name.strip_suffix("_text").unwrap_or(name));
    let mut paths: Vec<_> = std::fs::read_dir(&directory)
        .expect("a directory of seeds")
        .map(|e| e.expect("an entry").path())
        .collect();
    paths.sort();
    assert!(!paths.is_empty());
    paths
        .iter()
        .map(|p| std::fs::read(p).expect("a seed"))
        .collect()
}

fn options(iterations: usize, seed: u64) -> FuzzOptions {
    FuzzOptions {
        max_iterations: iterations,
        seed,
        max_input_len: 4096,
        base_energy: 10,
    }
}

fn short(name: &str, oracle: Oracle) {
    let mut campaign = Campaign::new();
    campaign.run(name, oracle, &seeds(name), &options(2_000, 0x5AFE));
    println!("{}", campaign.summary(name));
    assert!(campaign.failures.is_empty(), "{:?}", campaign.failures);
    assert!(campaign.iterations > 0 && campaign.accepted > 0);
}

fn long(name: &str, oracle: Oracle) {
    let seconds = std::env::var("SAFEX_FUZZ_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);
    let initial = seeds(name);
    let mut campaign = Campaign::new();
    let started = Instant::now();
    let mut round = 0;
    while started.elapsed() < Duration::from_secs(seconds) && campaign.failures.is_empty() {
        let mut from = initial.clone();
        from.extend(campaign.corpus.iter().cloned());
        campaign.run(name, oracle, &from, &options(20_000, round));
        round += 1;
    }
    println!("{} in {:?}", campaign.summary(name), started.elapsed());
    assert!(campaign.failures.is_empty(), "{:?}", campaign.failures);
}

/// The sabotage control: judged against an oracle that lets leading zeros
/// through, the IPv4 target must fail, and say nothing about the input.
#[test]
fn a_planted_difference_is_found() {
    fn wrong(s: &str) -> bool {
        s.split('.').count() == 4 && s.split('.').all(|o| o.parse::<u8>().is_ok())
    }
    let mut campaign = Campaign::new();
    let seeds = vec![b"0.0.0.0".to_vec(), b"10.20.30.40".to_vec()];
    campaign.run("ipv4_address", wrong, &seeds, &options(20_000, 1));
    println!("{}", campaign.summary("sabotaged"));
    assert!(
        !campaign.failures.is_empty(),
        "the difference was not found"
    );
    assert!(campaign.failures[0].starts_with("not ok 1 - fuzz/safex-std/ipv4_address [fuzz-panic:"));
}

macro_rules! targets {
    ($($short:ident, $long:ident: $name:ident;)*) => {$(
        #[test]
        fn $short() {
            short(stringify!($name), oracles::$name);
        }

        #[test]
        #[ignore = "a long campaign; see the module documentation"]
        fn $long() {
            long(stringify!($name), oracles::$name);
        }
    )*};
}

targets! {
    short_ipv4_address, long_ipv4_address: ipv4_address;
    short_uuid, long_uuid: uuid;
    short_versioned_uuid, long_versioned_uuid: versioned_uuid;
    short_hex_colour, long_hex_colour: hex_colour;
    short_email_address, long_email_address: email_address;
    short_dot_atom_email_address, long_dot_atom_email_address: dot_atom_email_address;
    short_full_date, long_full_date: full_date;
    short_full_time, long_full_time: full_time;
    short_date_time, long_date_time: date_time;
    short_semantic_version, long_semantic_version: semantic_version;
    short_unsigned_integer, long_unsigned_integer: unsigned_integer;
    short_integer, long_integer: integer;
    short_decimal_number, long_decimal_number: decimal_number;
    short_json_number, long_json_number: json_number;
    short_host_name, long_host_name: host_name;
    short_http_url, long_http_url: http_url;
    short_mime_type, long_mime_type: mime_type;
    short_email_address_text, long_email_address_text: email_address_text;
    short_dot_atom_email_address_text, long_dot_atom_email_address_text: dot_atom_email_address_text;
    short_full_date_text, long_full_date_text: full_date_text;
    short_full_time_text, long_full_time_text: full_time_text;
    short_date_time_text, long_date_time_text: date_time_text;
    short_semantic_version_text, long_semantic_version_text: semantic_version_text;
    short_http_url_text, long_http_url_text: http_url_text;
    short_mime_type_text, long_mime_type_text: mime_type_text;
}
