//! # Findings: the ten codes of VER18 section 8.7, and the three ways a run can fail
//!
//! Every refusal in this crate is one of three things, and **none of them is a pass**:
//!
//! ```text
//!   Failure::Finding        a VER18 finding code (HW01 .. HW10) and a message
//!   Failure::Counterexample an obligation is SAT: the design or its spec is wrong (HW03);
//!                           the decoded model has already been replayed
//!   Failure::Internal       something that should be impossible happened (a SAT model that
//!                           does not replay, a solver model that violates its own CNF).
//!                           It has no VER18 code on purpose: it is a bug in this crate, the
//!                           encoder or the solver, never a verdict about the chip.
//! ```
//!
//! The only way to obtain a receipt row is `Ok(..)` from the proving functions, which exists
//! only after UNSAT *and* an accepted DRAT (or an exhaustive enumeration that agrees with it).
//! There is no `Ok` variant that carries "probably".
//!
//! ## Words
//!
//! Messages are human text. Like labels, they never use the forbidden words of VER18 section
//! 8.6 (see `labels::FORBIDDEN_WORDS`); a test walks every message this module can build.

use std::fmt;

/// A VER18 finding code (section 8.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Code {
    /// Inputs: unsupported or malformed netlist, more than the allowed bits or size.
    Hw01,
    /// The engines disagree (reserved: the cycle simulator is a later slice).
    Hw02,
    /// An obligation is SAT: a counterexample.
    Hw03,
    /// The DRAT or LRAT proof is rejected under the default checker limits (or the two checkers disagree).
    Hw04,
    /// No verdict: `Unknown`, or over the route budget.
    Hw05,
    /// The control is not SAT, or its model does not replay.
    Hw06,
    /// Non-vacuity: the constraints are unsatisfiable.
    Hw07,
    /// Calibration: enumeration and SAT disagree.
    Hw08,
    /// The receipts file is absent or stale.
    Hw09,
    /// Structural: a malformed claim (an environment that reads state, a wrong spec shape).
    Hw10,
}

impl Code {
    /// Every code, for tests.
    pub const ALL: [Code; 10] = [
        Code::Hw01,
        Code::Hw02,
        Code::Hw03,
        Code::Hw04,
        Code::Hw05,
        Code::Hw06,
        Code::Hw07,
        Code::Hw08,
        Code::Hw09,
        Code::Hw10,
    ];

    /// The spelling used in output: `HW01` .. `HW10`.
    pub fn as_str(self) -> &'static str {
        match self {
            Code::Hw01 => "HW01",
            Code::Hw02 => "HW02",
            Code::Hw03 => "HW03",
            Code::Hw04 => "HW04",
            Code::Hw05 => "HW05",
            Code::Hw06 => "HW06",
            Code::Hw07 => "HW07",
            Code::Hw08 => "HW08",
            Code::Hw09 => "HW09",
            Code::Hw10 => "HW10",
        }
    }

    /// One line of what the code means (VER18 section 8.7).
    pub fn meaning(self) -> &'static str {
        match self {
            Code::Hw01 => "unsupported or malformed input, or over a size limit",
            Code::Hw02 => "the two engines disagree",
            Code::Hw03 => "an obligation is SAT: a counterexample",
            Code::Hw04 => "the DRAT or LRAT proof is rejected under the default checker limits",
            Code::Hw05 => "no verdict: unknown, or over the route budget",
            Code::Hw06 => "the control is not SAT, or its model does not replay",
            Code::Hw07 => "non-vacuity: the constraints are unsatisfiable",
            Code::Hw08 => "calibration: enumeration and SAT disagree",
            Code::Hw09 => "the receipts are absent or stale",
            Code::Hw10 => "structural: a malformed claim",
        }
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A decoded, replayed counterexample (VER18 section 6.5, `HW03`).
///
/// `i` is one value per primary input bit in AIG-input order (clock skipped), `s` one per
/// flop. `groups` names the compared groups (an output port, or `next-state`) that differ.
/// Replaying it on the concrete side reproduces the disagreement; that is checked before this
/// value is built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counterexample {
    /// The claim id.
    pub claim: String,
    /// The primary input bits `i`.
    pub i: Vec<bool>,
    /// The state bits `s` (empty for a combinational claim).
    pub s: Vec<bool>,
    /// The compared groups that disagree at this point.
    pub groups: Vec<String>,
}

/// Why a run did not produce evidence. See the module documentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// A VER18 finding.
    Finding {
        /// The code.
        code: Code,
        /// What happened.
        message: String,
    },
    /// `HW03`: the obligation is SAT and the model replays.
    Counterexample(Box<Counterexample>),
    /// Two readings of one refinement obligation differ: the graph, the concrete predicates
    /// and the engines do not agree on a model. It is a kind of its own so that a caller can
    /// tell it from a control that did not fire without reading the message.
    Disagreement {
        /// `HW06` for a control's model, `None` for an internal error (as [`Failure::code`]
        /// and the message text say).
        code: Option<Code>,
        /// What happened.
        message: String,
    },
    /// A bug in this crate, the encoder or the solver. Never a verdict about the chip.
    Internal(String),
}

impl Failure {
    /// A finding.
    pub fn finding(code: Code, message: impl Into<String>) -> Failure {
        Failure::Finding {
            code,
            message: message.into(),
        }
    }

    /// The VER18 code, or `None` for an internal error.
    pub fn code(&self) -> Option<Code> {
        match self {
            Failure::Finding { code, .. } => Some(*code),
            Failure::Counterexample(_) => Some(Code::Hw03),
            Failure::Disagreement { code, .. } => *code,
            Failure::Internal(_) => None,
        }
    }
}

/// Render bits LSB first as `0`/`1` text, at most 64 of them, then `...`: a counterexample
/// can be wide and a message must stay short (a diagnostic is work too).
fn bits_text(bits: &[bool]) -> String {
    let mut t: String = bits
        .iter()
        .take(64)
        .map(|&b| if b { '1' } else { '0' })
        .collect();
    if bits.len() > 64 {
        t.push_str("...");
    }
    t
}

/// Echo caller-controlled text in a message: printable ASCII only (anything else becomes `?`),
/// at most 160 characters, and every forbidden word (VER18 8.6) overwritten with `*`, so a
/// message can never carry what a receipt may not, and can never be made huge or multi-line.
pub(crate) fn echo(text: &str) -> String {
    let mut out: String = text
        .chars()
        .take(160)
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '?'
            }
        })
        .collect();
    let lower = out.to_ascii_lowercase();
    let mut bytes = out.clone().into_bytes();
    for w in crate::labels::FORBIDDEN_WORDS {
        let mut from = 0;
        while let Some(pos) = lower[from..].find(w) {
            for b in &mut bytes[from + pos..from + pos + w.len()] {
                *b = b'*';
            }
            from += pos + w.len();
        }
    }
    // Only ASCII bytes were replaced by ASCII `*`, so this is valid UTF-8.
    out = String::from_utf8(bytes).unwrap_or_default();
    if text.chars().count() > 160 {
        out.push_str("...");
    }
    out
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Finding { code, message } => write!(f, "{code}: {message}"),
            Failure::Counterexample(c) => {
                write!(
                f,
                "HW03: counterexample for {}: input bits (LSB first) {} state bits {} differ in {}",
                echo(&c.claim),
                bits_text(&c.i),
                bits_text(&c.s),
                c.groups.iter().map(|g| echo(g)).collect::<Vec<_>>().join(","),
            )
            }
            // Worded as the finding or internal error it is.
            Failure::Disagreement {
                code: Some(code),
                message,
            } => write!(f, "{code}: {message}"),
            Failure::Disagreement {
                code: None,
                message,
            } => write!(f, "internal error: {message}"),
            Failure::Internal(m) => write!(f, "internal error: {m}"),
        }
    }
}

impl std::error::Error for Failure {}
