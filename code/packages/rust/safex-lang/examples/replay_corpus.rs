//! What a directory of fuzz inputs reaches: to compare corpora made by
//! different tools, or to re-run one input.
//!
//! ```text
//! SAFEX_FUZZ_REPLAY=DIR SAFEX_FUZZ_TARGET=parse_source|parse_modules \
//!     cargo run --release -p safex-lang --example replay_corpus
//! ```
//!
//! This is a tool and not a test, so that `cargo test -- --ignored` needs no
//! settings. It never succeeds without having run something: a missing setting,
//! an empty directory, or anything in it that is not a small regular file exits
//! with status 2, and an input that fails its target exits with status 1.

#[path = "../tests/fuzz_support/targets.rs"]
mod targets;

use coding_adventures_test_bootstrap::fuzz::FuzzOutcome;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;
use targets::{execute, files, parse_modules, parse_source, Target};

/// The exit status for "nothing was replayed".
const NOTHING_RUN: u8 = 2;

fn usage(problem: &str) -> ExitCode {
    eprintln!("replay_corpus: {problem}");
    eprintln!("set SAFEX_FUZZ_REPLAY=DIR and SAFEX_FUZZ_TARGET=parse_source|parse_modules");
    ExitCode::from(NOTHING_RUN)
}

fn main() -> ExitCode {
    let Ok(directory) = std::env::var("SAFEX_FUZZ_REPLAY") else {
        return usage("SAFEX_FUZZ_REPLAY is not set");
    };
    let Ok(name) = std::env::var("SAFEX_FUZZ_TARGET") else {
        return usage("SAFEX_FUZZ_TARGET is not set");
    };
    let target: Target = match name.as_str() {
        "parse_source" => parse_source,
        "parse_modules" => parse_modules,
        _ => return usage("there is no such target"),
    };
    let inputs = match files(Path::new(&directory)) {
        Ok(inputs) => inputs,
        Err(problem) => return usage(&problem),
    };
    if inputs.is_empty() {
        return usage("the directory holds no inputs");
    }
    let mut reached = BTreeSet::new();
    let mut failed = 0;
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
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
