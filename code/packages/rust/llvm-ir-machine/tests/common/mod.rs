//! Helpers: wrap snippets in a module, load, run.
#![allow(dead_code)]

use llvm_ir_machine::{load, Host, Limits, LoadCode, LoadError, Outcome, Report};

pub const TRIPLE: &str = "target triple = \"x86_64-unknown-linux-gnu\"\n";

pub const LIMITS: Limits = Limits { steps: 100_000, memory: 1 << 20, frames: 64 };

/// What one run produced.
pub struct Ran {
    pub report: Report,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// `top` (globals, declares, other functions) under the pinned triple.
pub fn module(top: &str) -> String {
    format!("{TRIPLE}{top}")
}

/// A module whose `@main` has this body and returns `i64`.
pub fn main_with(top: &str, body: &str) -> String {
    module(&format!("{top}\ndefine i64 @main() {{\n{body}\n}}\n"))
}

pub fn run_with(text: &str, input: &[u8], limits: Limits) -> Ran {
    let loaded = load(text).unwrap_or_else(|e| panic!("load: {e}\n{text}"));
    let (mut stdin, mut stdout, mut stderr) = (input, Vec::new(), Vec::new());
    let host = Host { stdin: &mut stdin, stdout: &mut stdout, stderr: &mut stderr };
    let report = loaded.run("main", &[], host, limits);
    Ran { report, stdout, stderr }
}

pub fn run(text: &str) -> Ran {
    run_with(text, b"", LIMITS)
}

/// The outcome of a `main` with this body.
pub fn outcome(top: &str, body: &str) -> Outcome {
    run(&main_with(top, body)).report.outcome
}

/// `main` with this body returns `want`.
pub fn returns(top: &str, body: &str, want: i64) {
    assert_eq!(outcome(top, body), Outcome::Returned(want as u64), "{top}\n{body}");
}

/// The load is refused with this code.
pub fn rejects(text: &str, want: LoadCode) {
    match load(text) {
        Err(LoadError::Rejected { code, .. }) => assert_eq!(code, want, "{text}"),
        other => panic!("expected {want:?}, got {:?}\n{text}", other.map(|_| "loaded")),
    }
}

pub fn unmodelled(text: &str) {
    match load(text) {
        Err(LoadError::Unmodelled { .. }) => {}
        other => panic!("expected unmodelled, got {:?}\n{text}", other.map(|_| "loaded")),
    }
}
