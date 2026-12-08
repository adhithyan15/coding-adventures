//! # Labels: what is printed, and what is never printed (VER18 section 8.6)
//!
//! The strings are exact. A test asserts each, and a second test asserts that none of the
//! forbidden words appears in any label (the pattern of `vos-model-sat`'s `labels.rs`).
//!
//! ```text
//!   enumerated, full         block, exhaustive over the full input domain; ...
//!   enumerated, restricted   block, exhaustive over a restricted domain; ...
//!   sat-drat                 SAT-miter, DRAT certificate checked by drat-check; ...
//!   sat-drat, collapsed      the row above plus  collapsed (<reason>)
//!   (later slices)           induction, bmc(N), refine
//! ```
//!
//! The honest ceiling: a SAT-miter UNSAT whose DRAT our own `drat-check` accepts is
//! **checked**, never anything stronger. The one word the report grammar needs for the
//! generator label is written by the manifest emitter and nowhere in this crate.

/// An enumerated row, `domain: full`.
pub const LABEL_ENUM_FULL: &str =
    "block, exhaustive over the full input domain; specification checked against a native function";

/// An enumerated row, restricted domain.
pub const LABEL_ENUM_RESTRICTED: &str =
    "block, exhaustive over a restricted domain; not a claim about all states";

/// A `sat-drat` row that did not collapse.
pub const LABEL_SAT_DRAT: &str =
    "SAT-miter, DRAT certificate checked by drat-check; assumes the encoder and the checker";

/// An `induction` base or step row (a later slice; the string is frozen now).
pub const LABEL_INDUCTION: &str =
    "inductive invariant, DRAT certificates checked by drat-check; assumes the encoder and the checker";

/// A `refine` row that observes every memory port (a later slice).
pub const LABEL_REFINE_OBS: &str = "step refinement of the netlist to the ISA model including memory-port observations, DRAT certificate checked; model is Rust, not Warrant";

/// A `refine` row without memory-port observation (a later slice).
pub const LABEL_REFINE_NO_OBS: &str = "correct given supplied bytes: next state only, memory ports not observed; not a basis for gate.isa-equivalence";

/// Words no label or message may contain (VER18 section 8.6). Matched case-insensitively.
pub const FORBIDDEN_WORDS: [&str; 7] = [
    "proved",
    "verified",
    "shipped",
    "certified-correct",
    "proof of correctness",
    "silicon",
    "fabricated",
];

/// Why a miter collapsed (VER18 6.6): the closed set a label can carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollapseReason {
    /// `Bad` is the constant false edge: structural hashing decided it before any CNF.
    ConstantFold,
    /// The CNF is not trivial but unit propagation alone refutes it.
    PropagationOnly,
}

impl CollapseReason {
    /// The spelling the table and the label use.
    pub fn as_str(self) -> &'static str {
        match self {
            CollapseReason::ConstantFold => "constant-fold",
            CollapseReason::PropagationOnly => "propagation-only",
        }
    }
}

/// `bmc(N)` label (a later slice).
pub fn label_bmc(n: u32) -> String {
    format!("bounded model check to {n} clocks after reset, DRAT certificate checked by drat-check")
}

/// The `sat-drat` label with `collapsed (<reason>)` appended.
pub fn label_sat_collapsed(reason: CollapseReason) -> String {
    format!("{LABEL_SAT_DRAT}; collapsed ({})", reason.as_str())
}

/// The label as one table token: spaces become `_` so a row stays one line.
pub fn label_token(label: &str) -> String {
    label.replace(' ', "_")
}

/// The first forbidden word in `text`, if any (case-insensitive).
pub fn forbidden_word_in(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    FORBIDDEN_WORDS.into_iter().find(|w| lower.contains(w))
}
