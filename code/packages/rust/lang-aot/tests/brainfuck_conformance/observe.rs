//! What a run showed, and the one comparator (BF08 §4).
//!
//! The comparator is exact: stdout bytes are compared as bytes, never trimmed
//! and never decoded.  It takes an [`Observed`] value and knows nothing about
//! which engine produced it, so a test can hand it a sabotaged one.

use super::corpus::Expect;

/// How a run ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    Returned,
    /// Trapped with a kind read from the column's trap channel.
    Trapped(String),
    /// The front end refused the source.
    Refused { reason: String, at: Option<(u32, u32)> },
    /// The back end refused with a typed capability refusal.
    Unsupported(String),
    /// The program could not be built (emit, link, assemble or load).
    CompileError { stage: &'static str, what: String },
    /// The program ran and died without a typed trap, or timed out.
    Crash { stage: &'static str, what: String },
}

/// The process exit status.  In-process engines report `main`'s value (§1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// No status to read: an in-process engine that did not return.
    None,
    Code(i32),
    Signal(i32),
}

impl Exit {
    pub fn nonzero(self) -> bool {
        matches!(self, Exit::Signal(_)) || matches!(self, Exit::Code(c) if c != 0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observed {
    pub ending: Ending,
    pub stdout: Vec<u8>,
    pub exit: Exit,
    /// JIT only: did `main` run as compiled code?
    pub jit_compiled: Option<bool>,
}

impl Observed {
    /// A run that produced no output and no status.
    pub fn failed(ending: Ending) -> Observed {
        Observed { ending, stdout: Vec::new(), exit: Exit::None, jit_compiled: None }
    }
}

/// The names of the observables that differ; empty means the run is right.
///
/// `has_process` says whether the engine is a compiled artifact run as a
/// process.  Such an engine must exit non-zero when it traps; an in-process
/// engine has no status to check then.
pub fn differences(expect: &Expect, got: &Observed, has_process: bool) -> Vec<&'static str> {
    let mut d = Vec::new();
    match expect {
        Expect::Returned { stdout } => {
            if got.ending != Ending::Returned {
                d.push("ending");
            }
            if &got.stdout != stdout {
                d.push("stdout");
            }
            if got.exit != Exit::Code(0) {
                d.push("exit");
            }
        }
        Expect::Trapped { stdout, kind } => {
            match &got.ending {
                Ending::Trapped(k) if k == kind => {}
                Ending::Trapped(_) => d.push("trap"),
                _ => d.push("ending"),
            }
            if &got.stdout != stdout {
                d.push("stdout");
            }
            if has_process && !got.exit.nonzero() {
                d.push("exit");
            }
        }
        Expect::Refused { reason, at } => match &got.ending {
            Ending::Refused { reason: r, at: a } => {
                if r != reason {
                    d.push("reason");
                }
                // A case without a position (the nesting limit) does not
                // claim the one the parser reports.
                if at.is_some() && a != at {
                    d.push("position");
                }
            }
            _ => d.push("ending"),
        },
    }
    d
}
