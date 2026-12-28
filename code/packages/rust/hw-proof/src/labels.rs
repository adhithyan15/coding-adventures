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
//!   induction (base, step)   inductive invariant, DRAT certificates checked by drat-check; ...
//!   bmc(N)                   bounded model check to N clocks after reset, DRAT certificate ...
//!   (a later slice)          refine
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

/// A `refine` row that observes every memory port, against a machine **a client built on top of
/// the ISA model** (a one-clock wrapper that states a frame the model does not: the first-byte
/// frame of `ingot4-proofs`, VER18 7.6.6). The wrapper is the client's own Rust, so the row says
/// so, and it is not a basis for `gate.isa-equivalence`.
pub const LABEL_REFINE_WRAPPED: &str = "one-clock step refinement of the netlist to a machine built on the ISA model, including memory-port observations, DRAT certificate checked; the first-byte frame is stated by the client, not by the ISA model; model is Rust, not Warrant; not a basis for gate.isa-equivalence";

/// A `refine` row without memory-port observation (a later slice).
pub const LABEL_REFINE_NO_OBS: &str = "correct given supplied bytes: next state only, memory ports not observed; not a basis for gate.isa-equivalence";

/// A `refine` row of a transition system that is not a netlist (VER04y 7.2, slice 6a): a
/// system with no reset pin, whose rows rest on its own `init`.
pub const LABEL_REFINE_SYSTEM: &str = "step refinement of a transition system to a machine, DRAT certificate checked by drat-check; not a statement about any netlist; not a basis for gate.isa-equivalence; assumes the encoder, the construction of the system and the checker";

/// The `init` row of such a system: its initial states map into the machine's.
pub const LABEL_INIT_SYSTEM: &str = "initial states of a transition system map to initial states of a machine, DRAT certificate checked by drat-check; not a statement about any netlist; assumes the encoder, the construction of the system and the checker";

/// An `inv/base` or `inv/step` row of a system with no reset pin (VER04y 6.1 (1)).
pub const LABEL_INDUCTION_SYSTEM: &str = "inductive invariant of a transition system, DRAT certificate checked by drat-check; not a statement about any netlist; assumes the encoder, the construction of the system and the checker";

/// The `refine` row of a Warrant machine whose implementation has an `out` (VER04y 7.5).
pub const LABEL_WARRANT_OBSERVED: &str = "step refinement of a Warrant machine to a Warrant machine; outputs compared: the implementation machine's own declared out; not a statement about any netlist; not a basis for gate.isa-equivalence; DRAT certificates checked by drat-check; assumes the encoder, the lowering and the checker";

/// The `refine` row of a Warrant machine with no `out` (VER04y 7.5).
pub const LABEL_WARRANT_NO_OUT: &str = "correct given supplied inputs: next state only, no outputs observed; not a statement about any netlist; not a basis for gate.isa-equivalence";

const SHARED_HEAD: &str = "; implementation and specification share model text (";
const SHARED_TAIL: &str = "): the semantics of the shared models rest on the lock-step test (tested), not on this claim";

/// The label of a Warrant `refine` row (VER04y 7.5): one of the two above, plus the
/// shared-text sentence when `shared` (the models both `step`s call) is not empty.
///
/// ```text
///   out observed?   shared        label
///   yes             none          LABEL_WARRANT_OBSERVED
///   no              none          LABEL_WARRANT_NO_OUT
///   either          alu_add       the above + "; ... share model text (alu_add): ..."
/// ```
pub fn label_warrant<S: AsRef<str>>(observed: bool, shared: &[S]) -> String {
    let base = if observed {
        LABEL_WARRANT_OBSERVED
    } else {
        LABEL_WARRANT_NO_OUT
    };
    if shared.is_empty() {
        return base.to_string();
    }
    let names: Vec<&str> = shared.iter().map(AsRef::as_ref).collect();
    format!("{base}{SHARED_HEAD}{}{SHARED_TAIL}", names.join(", "))
}

/// Whether `label` is exactly a [`label_warrant`] string. The names of the shared sentence
/// must be identifiers, so the label cannot carry free text.
pub fn is_warrant_label(label: &str) -> bool {
    [LABEL_WARRANT_OBSERVED, LABEL_WARRANT_NO_OUT]
        .into_iter()
        .any(|base| match label.strip_prefix(base) {
            Some("") => true,
            Some(rest) => rest
                .strip_prefix(SHARED_HEAD)
                .and_then(|r| r.strip_suffix(SHARED_TAIL))
                .is_some_and(|names| {
                    names.split(", ").all(|n| {
                        !n.is_empty()
                            && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    })
                }),
            None => false,
        })
}

/// A mutation-adequacy row (VER18 7.6.5): every single-site mutant was killed by a claim of
/// the set or justified equivalent, and every justification is structural, exhaustive or
/// DRAT-checked.
pub const LABEL_MUTATION: &str = "mutation adequacy: every single-site mutant was killed by a claim of the set or justified equivalent; kills are replayed counterexamples; equivalents are structural, exhaustive or DRAT-checked; assumes the encoder and the checker";

/// The same row when some equivalent rests on a sampled or declared-unobserved argument.
pub const LABEL_MUTATION_TESTED: &str = "mutation adequacy: every single-site mutant was killed by a claim of the set or justified equivalent; kills are replayed counterexamples; some equivalents are tested, not checked; assumes the encoder and the checker";

/// The label of a mutation row for a run that covers `1` mutant in `stride` (VER18 7.6.5).
/// `stride` 1 is the whole list and gets [`LABEL_MUTATION`] or [`LABEL_MUTATION_TESTED`]; any
/// other stride gets a label that says **sampled mutant (1 in N)**, never "every single-site
/// mutant", so a sample receipt cannot be mistaken for the whole audit.
pub fn mutation_label(stride: usize, all_checked: bool) -> String {
    match (stride, all_checked) {
        (0 | 1, true) => LABEL_MUTATION.to_string(),
        (0 | 1, false) => LABEL_MUTATION_TESTED.to_string(),
        (n, checked) => format!(
            "mutation adequacy of a sample: every sampled mutant (1 in {n}) was killed by a claim of the set or justified equivalent; kills are replayed counterexamples; {} equivalents are {}; the other mutants were not examined; assumes the encoder and the checker",
            if checked { "all" } else { "some" },
            if checked {
                "structural, exhaustive or DRAT-checked"
            } else {
                "tested, not checked"
            },
        ),
    }
}

/// Whether `label` (as a receipt token) is one of the two labels of a **full** run.
pub fn is_full_mutation_label(label: &str) -> bool {
    label == label_token(LABEL_MUTATION) || label == label_token(LABEL_MUTATION_TESTED)
}

/// A vacuity row (VER18 7.6.5).
pub const LABEL_VACUITY: &str = "vacuity check: the constraint or start set is satisfiable and the claim depends on its outputs; a statement about the claim, not about the design";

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

/// `bmc(N)` label (VER18 8.6). `bounded model check to N clocks after reset`: `N` counts the
/// states `s_0 .. s_{N-1}` the property was checked on, `s_0` being the state after the
/// reset clock (VER18 14.4).
pub fn label_bmc(n: u32) -> String {
    format!("bounded model check to {n} clocks after reset, DRAT certificate checked by drat-check")
}

/// The `N` of a `bmc(N)` label, if `label` is exactly `label_bmc(N)` for some `N >= 1`.
pub fn bmc_label_bound(label: &str) -> Option<u32> {
    let n: u32 = label
        .strip_prefix("bounded model check to ")?
        .strip_suffix(" clocks after reset, DRAT certificate checked by drat-check")?
        .parse()
        .ok()?;
    (n >= 1 && label_bmc(n) == label).then_some(n)
}

/// The `sat-drat` label with `collapsed (<reason>)` appended.
pub fn label_sat_collapsed(reason: CollapseReason) -> String {
    format!("{LABEL_SAT_DRAT}; collapsed ({})", reason.as_str())
}

/// The label as one table token: spaces become `_` so a row stays one line.
pub fn label_token(label: &str) -> String {
    label.replace(' ', "_")
}

/// The first forbidden word in `text`, if any (case-insensitive, **as a substring**). This is
/// the rule for labels and messages, which are prose this crate writes.
pub fn forbidden_word_in(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    FORBIDDEN_WORDS.into_iter().find(|w| lower.contains(w))
}

/// The first forbidden word an **identifier** carries, if any (case-insensitive, **as whole
/// tokens**). An identifier is split on its separators `_ . / -`; a forbidden word is carried
/// when its own words (split on space and `-`) appear as consecutive tokens.
///
/// ```text
///   gate/x/improved-adder    tokens  gate x improved adder       none: "improved" is not "proved"
///   gate/x/proved            tokens  gate x proved               "proved"
///   top.Certified-Correct    tokens  top certified correct       "certified-correct"
///   a/proof_of.correctness   tokens  a proof of correctness      "proof of correctness"
/// ```
///
/// Identifiers are names chosen by a chip's author (a module, a claim, a constraint), not
/// prose: a substring rule would refuse `improved`, `approved` or `unverified`, which say
/// nothing the rule exists to prevent. The exact words stay refused, however they are
/// separated. The price, accepted here: a word glued to other letters with no separator
/// (`isproved`) is a different token and passes.
pub fn forbidden_word_in_id(id: &str) -> Option<&'static str> {
    let is_sep = |c: char| matches!(c, '_' | '.' | '/' | '-');
    let lower = id.to_ascii_lowercase();
    let tokens: Vec<&str> = lower.split(is_sep).filter(|t| !t.is_empty()).collect();
    FORBIDDEN_WORDS.into_iter().find(|w| {
        let parts: Vec<&str> = w.split([' ', '-']).collect();
        tokens.windows(parts.len()).any(|win| win == parts)
    })
}
