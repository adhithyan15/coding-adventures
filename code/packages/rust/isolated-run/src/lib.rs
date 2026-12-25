//! # isolated-run: overflows, aborts and hangs as ordinary test results
//!
//! Some failures cannot be observed from inside the process that has them. A
//! stack overflow is an **abort**: `catch_unwind` never sees it, and it takes
//! the whole test binary down, every other test included. An endless loop on
//! a thread cannot be stopped at all. The cure for both is the same as a fuse
//! in a house: put the risky thing on its own circuit. Here the circuit is a
//! **child process**.
//!
//! ```text
//!   parent test                         child (the same test binary again)
//!   -----------                         ----------------------------------
//!   run("deep", input, limits)  ----->  child_entry(CASES)
//!                                         thread with limits.stack_bytes
//!                                           -> the case "deep"
//!   read the record, or notice  <-----  one record line, or a crash,
//!   the crash / kill on timeout         or silence
//! ```
//!
//! ## Use
//!
//! ```no_run
//! use isolated_run::{Case, Limits, Runner};
//!
//! /// The code under test: it must *report* input that nests too deeply.
//! fn deep(input: &str) -> Result<String, String> {
//!     match input.len() {
//!         0..=64 => Ok(String::new()),
//!         _ => Err("nested too deeply".into()),
//!     }
//! }
//! const CASES: &[Case] = &[Case::new("deep", deep)];
//!
//! // In a test file these two are `#[test]` functions.
//! fn child_entry() {
//!     isolated_run::child_entry(CASES);
//! }
//!
//! fn deep_input_is_contained() {
//!     // 1 MiB stack, 10 s: Ok or TypedErr passes, anything else fails.
//!     Runner::for_test("child_entry")
//!         .unwrap()
//!         .assert_contained("deep", &"(".repeat(10_000), &Limits::default());
//! }
//! # fn main() { child_entry(); deep_input_is_contained(); }
//! ```
//!
//! This crate is test infrastructure. It starts processes and reads the clock,
//! so it must only ever be a **dev-dependency**. See `TF02-isolated-run.md`.

#![forbid(unsafe_code)]

mod child;
mod host;
mod record;

#[cfg(test)]
mod fuzz_tests;

// Lets the unit tests measure what an endless child costs the parent.
#[cfg(test)]
coding_adventures_test_bootstrap::install_counting_allocator!();

use std::path::PathBuf;
use std::time::Duration;

pub use child::{child_entry, MAX_INPUT};

/// One named thing to run in a child. The function returns `Ok` for success or
/// `Err` for an error the code under test *reported*, which is a good outcome
/// for a hostile input. Panics and crashes are detected for you.
///
/// A case that builds a [`std::process::Command`] should call
/// `.env_remove("ISOLATED_RUN_REQUEST")` on it. Whatever the case starts
/// otherwise inherits the request. A case may not use a [`Runner`] itself.
///
/// The case is trusted not to forge the record: it shares the child process,
/// so it could write its own verdict.
#[derive(Clone, Copy, Debug)]
pub struct Case {
    pub(crate) name: &'static str,
    pub(crate) run: fn(&str) -> Result<String, String>,
}

impl Case {
    /// Name a function so a parent can ask for it.
    pub const fn new(name: &'static str, run: fn(&str) -> Result<String, String>) -> Self {
        Case { name, run }
    }
}

/// The bounds on one run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Stack of the thread the case runs on. The platform may round a very
    /// small value up to its minimum.
    pub stack_bytes: usize,
    /// Wall-clock limit for the whole child, start-up included.
    pub timeout: Duration,
    /// Most bytes of child standard output the parent will keep.
    pub output_cap: usize,
}

impl Default for Limits {
    /// A 1 MiB stack (the smallest main stack we ship on), 10 s, 1 MiB.
    fn default() -> Self {
        Limits {
            stack_bytes: 1 << 20,
            timeout: Duration::from_secs(10),
            output_cap: 1 << 20,
        }
    }
}

/// How a child process ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Termination {
    /// It exited with this status. On Windows a stack overflow is
    /// `0xC00000FD` here.
    Code(i32),
    /// Unix only: a signal ended it. A Rust stack overflow is `SIGABRT` (6).
    Signal(i32),
    /// The platform gave neither.
    Unknown,
}

/// Why a child gave no usable verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbortReason {
    /// It did not exit with status 0.
    Died,
    /// It exited 0 without writing a record.
    NoRecord,
    /// Its record was malformed, truncated or repeated.
    BadRecord,
    /// The case returned more than 64 KiB.
    ResultTooBig,
    /// It wrote more than the output cap and was killed.
    OutputFlood,
    /// The pipe from it could not be read.
    ReadFailed,
}

/// Details of [`Outcome::Aborted`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Abort {
    /// How the process ended.
    pub end: Termination,
    /// Why that is not a verdict.
    pub reason: AbortReason,
}

/// What one isolated run showed. Only `Ok` and `TypedErr` mean the case came
/// back under its own control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The case returned `Ok`.
    Ok(String),
    /// The case returned `Err`.
    TypedErr(String),
    /// The case panicked with this message.
    Panicked(String),
    /// The child crashed, or otherwise ended without a usable verdict.
    Aborted(Abort),
    /// The wall-clock limit passed and the child was killed.
    TimedOut,
    /// The case never ran.
    LaunchFailed(String),
}

/// An [`Outcome`] together with the process it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// What happened.
    pub outcome: Outcome,
    /// The child's process id, if one was started.
    pub child_pid: Option<u32>,
    /// `false` only if a child was started and had still not ended when the
    /// runner gave up on it, a grace period after killing it.
    pub reaped: bool,
}

/// Which program to start as the child, and with which arguments. Both are
/// values the caller supplies, so a test can inject a broken one.
#[derive(Clone, Debug)]
pub struct Runner {
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<String>,
    /// Why every run must be `LaunchFailed`, if it must.
    pub(crate) refused: Option<&'static str>,
}

impl Runner {
    /// A child that calls [`child_entry`] after being started with `args`.
    pub fn new(program: impl Into<PathBuf>, args: Vec<String>) -> Self {
        Runner {
            program: program.into(),
            args,
            refused: None,
        }
    }

    /// The usual case: run this test binary again, selecting the one test
    /// that calls [`child_entry`]. `entry` is that test's full name. A wrong
    /// name selects no test, so every run is `Aborted`, never a silent pass.
    /// A name starting with `-` would be read by the test harness as an
    /// option, so every run is then `LaunchFailed`.
    pub fn for_test(entry: &str) -> std::io::Result<Self> {
        let args = ["--exact", entry, "--nocapture", "--test-threads=1"];
        let mut runner = Runner::new(std::env::current_exe()?, args.map(String::from).to_vec());
        if entry.starts_with('-') {
            runner.refused = Some("a test name cannot start with '-'");
        }
        Ok(runner)
    }

    /// Run the case called `case` on `input` within `limits`.
    pub fn run(&self, case: &str, input: &str, limits: &Limits) -> Report {
        host::run(self, case, input, limits)
    }

    /// Run a case that must come back under its own control.
    ///
    /// # Panics
    ///
    /// Unless the outcome is `Ok` or `TypedErr`.
    #[track_caller]
    pub fn assert_contained(&self, case: &str, input: &str, limits: &Limits) -> Outcome {
        let outcome = self.run(case, input, limits).outcome;
        assert!(
            matches!(outcome, Outcome::Ok(_) | Outcome::TypedErr(_)),
            "case {case:?} on {} bytes of stack within {:?}: expected Ok or TypedErr, got {outcome:?}",
            limits.stack_bytes,
            limits.timeout,
        );
        outcome
    }
}
