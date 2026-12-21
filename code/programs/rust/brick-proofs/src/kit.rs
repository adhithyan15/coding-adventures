//! # The shape of a brick on the proofs side (ING05 sections 2.2, 2.4 and 7.1, slice K3)
//!
//! A *brick* is a reusable hardware block whose proofs are filed under the brick, not under a
//! chip.  On the proofs side, one brick is **one source file** under `src/bricks/` that exports a
//! `Brick` type implementing [`BrickProof`]: what the brick is called, which parameter sets it
//! registers, how to build the module for each, what its model files are, and how to prove it.
//!
//! ```text
//!   src/bricks/ripple_adder.rs          src/bricks/<next brick>.rs        (one file per brick)
//!            |                                    |
//!            +----------- src/bricks/mod.rs ------+     generated index: one line per file
//!                              |
//!                    kit::registry()  ---> brick_kit::Registry   (kind, invariants, parameter sets)
//!                    kit::receipt()   ---> hw_proof::brick::gen_brick  ---> receipts/<name>.txt
//!                    conform::conform ---> the checklist of ING05 2.14, one named reason per failure
//! ```
//!
//! ## `prove`, and why it is one function per brick
//!
//! ING05 speaks of a registered `prove(params)`.  The receipt is **one file per brick holding
//! every one of its parameter sets** (2.4), and the engine writes a receipt from the whole job
//! list at once, so the registered function is [`BrickProof::prove`]: it builds the netlists
//! and the claims of *every* registered parameter set and hands the jobs to a callback, which is
//! the engine (`gen_brick`).  A callback, not a return value, because a [`Job`] borrows its
//! netlist and its model, and both live inside `prove`.
//!
//! ## Roles and declared obligations
//!
//! * A parameter set is `real` (the instance a chip cites) or `twin` (the same generator at a
//!   small width, small enough to **enumerate**: ING05 2.8 and 2.14 item 6).
//! * `obligations` lists, per parameter set, the row suffixes the brick must produce (`miter`,
//!   `exhaustive`, ...).  A receipt cannot say that a row is *missing* (2.2: "what the receipt
//!   cannot say"), so the brick says what it must have, and `conform` compares.

use brick_kit::{Registration, Registry, RegistryError};
use hnl_flat::FlatNetlist;
use hw_proof::brick::{self, BrickError, BrickTag};
use hw_proof::{BrickKind, Code, Failure, Job, Limits};

/// Whether a parameter set is the instance a chip cites or its enumerable twin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The instance a chip cites (for example the 4-bit adder).
    Real,
    /// The same generator at a small width, enumerated in full.
    Twin,
}

/// One registered parameter set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetInfo {
    /// Canonical params (`width=4`).
    pub params: String,
    /// The module the builder emits for it (`ripple_adder_w4`).
    pub module: String,
    /// Real instance or twin.
    pub role: Role,
    /// The row suffixes the brick promises for this parameter set (`miter`, `exhaustive`).
    pub obligations: Vec<String>,
}

/// How strong a piece of evidence is.  The ladder of ING05 and VER18 is
/// `tested < bounded(N) < exhaustive < checked`; **`bounded(N)` is deliberately not a variant**:
/// ING05 2.10 says a time-dependent brick never labels a waveform `bounded(N)`, so a part of the
/// pattern that cannot be stated here is not expressible at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rung {
    /// Run on chosen inputs; says nothing about the others.
    Tested,
    /// Every case of a stated finite domain was run (enumeration, or a whole period of a machine
    /// with no inputs after reset).
    Exhaustive,
    /// A SAT miter whose DRAT certificate an independent checker accepted.
    Checked,
}

impl Rung {
    /// The word a report prints.
    pub fn word(self) -> &'static str {
        match self {
            Rung::Tested => "tested",
            Rung::Exhaustive => "exhaustive",
            Rung::Checked => "checked",
        }
    }
}

/// One part of the ING05 2.10 pattern that is **not a receipt row**: parts 2 and 3 (part 1 is the
/// receipt's own rows, read by `conform`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternPart {
    /// 2 or 3.
    pub part: u8,
    /// What was run and over what, in one sentence.
    pub what: String,
    /// The rung the evidence earns.
    pub rung: Rung,
    /// The method, in a few words.
    pub how: String,
}

/// What the callback of [`BrickProof::prove`] is: the engine, handed the whole job list.
pub type Engine<'a> = dyn FnMut(&[Job<'_>]) -> Result<String, Failure> + 'a;

/// One brick, as the proofs program sees it.  See the module documentation.
pub trait BrickProof {
    /// The brick's kebab-case name (`ripple-adder`).
    fn name(&self) -> &str;
    /// The current version (`vN`).
    fn version(&self) -> u32;
    /// Combinational or sequential.
    fn kind(&self) -> BrickKind;
    /// Declared invariants (empty for a combinational brick).
    fn invariants(&self) -> Vec<String> {
        Vec::new()
    }
    /// Every registered parameter set.
    fn sets(&self) -> Vec<SetInfo>;
    /// The module of `params` made the top of a flat netlist: the **instance form** the claim is
    /// about.  Out-of-range, non-canonical or unknown params are a typed `Err`, never a panic.
    fn build(&self, params: &str) -> Result<FlatNetlist, String>;
    /// Parameter strings the builder must refuse (the hostile corpus of the brick).
    fn hostile(&self) -> Vec<String> {
        Vec::new()
    }
    /// The model files the `spec` digest is taken over, `(name, text)`.
    fn model_files(&self) -> Vec<(String, String)>;
    /// The names of the model sabotages (deliberately wrong models) the brick lists.
    fn sabotages(&self) -> Vec<String>;
    /// For a time-dependent brick (ING05 2.10): **run** parts 2 and 3 of the pattern (the spec
    /// machine alone, and the netlist simulated from reset at the pins) and say what each earned.
    /// An empty list is right only for a brick that does not declare [`BrickProof::time_dependent`].  An `Err` is a
    /// failed part: the first clock at which a pin disagreed.
    fn pattern(&self) -> Result<Vec<PatternPart>, String> {
        Ok(Vec::new())
    }
    /// Whether the brick is about a sequence of clocks, so that row 6b must run (a brick declared
    /// time-dependent whose `pattern()` has no parts fails).
    ///
    /// There is deliberately **no default**: every brick must answer this question in its own
    /// registration, so a new time-dependent brick cannot skip row 6b by staying silent (row 6b
    /// is never opt-in by silence).
    fn time_dependent(&self) -> bool;
    /// The brick's reason, per registered parameter set, why some single-cell mutants may be
    /// equivalent **only under the claims' own `Env` and `Inv`** (conform row 5c, ING05 2.14).
    ///
    /// A mutant that every claim passes and that differs from the original somewhere the claims
    /// do not look is a place where the claims are narrower than the design.  Row 5c fails the
    /// brick for them (`sweep-constrained-equivalent`) unless this returns, for that parameter
    /// set, **the number of such mutants the brick expects and a reason**; the reason is printed
    /// with the sweep.  The count pins the waiver: row 5c fails when the observed count is not
    /// the stated one, and fails a stale statement when the observed count is 0.  `None` means
    /// "none expected": the sweep must have none.
    ///
    /// There is deliberately **no default**, for the same reason as [`BrickProof::time_dependent`]:
    /// a brick must answer in its own registration, so a brick that narrows its claims cannot do
    /// it by staying silent.  A justification states a fact about this instance a reviewer can
    /// check (which inputs the environment excludes and why); it is not a switch to make a gate
    /// pass, and an empty reason is refused.
    fn constrained_equivalents(&self, params: &str) -> Option<(usize, String)>;
    /// Whether the brick has **no size parameter** at all (a full adder: one column, nothing to
    /// scale).  Row 6 asks for a real instance and an enumerable twin, the same generator at a
    /// small size; a block that has no size has no such twin, and a renamed copy of the same
    /// gates would be a second claim about one circuit, not evidence about a generator.  A brick
    /// that answers `true` registers **exactly one** parameter set, role real, and that set must
    /// itself be enumerated over the full domain (conform row 6, ING05 2.14).
    ///
    /// There is deliberately **no default**, as for [`BrickProof::time_dependent`]: a brick that
    /// wants to skip the twin must say so in its own registration.
    fn no_size_parameter(&self) -> bool;
    /// Prove every registered parameter set: build, make the claims, call `engine` on the jobs.
    /// `sabotage` is `None` for the real models and `Some(i)` to substitute the `i`-th wrong
    /// model in every claim (it must then be **rejected** by the engine).
    fn prove(&self, sabotage: Option<usize>, engine: &mut Engine<'_>) -> Result<String, Failure>;
}

/// The budgets of a brick receipt: the route budget, enumeration up to 24 input bits.
pub fn limits() -> Limits {
    Limits {
        enum_bits: 24,
        ..Limits::default()
    }
}

/// The registration `brick-kit` takes for `b`.
pub fn registration(b: &dyn BrickProof) -> Registration {
    let mut r = Registration::new(b.name(), b.version(), b.kind());
    for i in b.invariants() {
        r = r.invariant(&i);
    }
    for s in b.sets() {
        r = r.param_set(&s.params, &s.module);
    }
    r
}

/// A registry holding `bricks`; the first refusal (grammar, slug collision, shared module name)
/// is returned and nothing partial is kept.
pub fn registry(bricks: &[&dyn BrickProof]) -> Result<Registry, RegistryError> {
    let mut registry = Registry::new();
    for b in bricks {
        registry.register(registration(*b))?;
    }
    Ok(registry)
}

/// `gate/brick/<name>/<slug>`: the id every row of the claim of `params` starts with.
pub fn claim_id(b: &dyn BrickProof, params: &str) -> Result<String, BrickError> {
    BrickTag::new(b.name(), b.version(), params, None)?.claim_prefix()
}

/// The brick tag every row of the claim of `params` carries (no contract digest until K6).
pub fn tag(b: &dyn BrickProof, params: &str) -> Result<BrickTag, BrickError> {
    BrickTag::new(b.name(), b.version(), params, None)
}

/// A refusal of the brick's own input as an engine finding.
pub fn refusal(message: impl Into<String>) -> Failure {
    Failure::finding(Code::Hw10, message)
}

/// The receipt text of `b`: the engine over every parameter set, the `brick-claim` lines
/// appended.  `sabotage` as in [`BrickProof::prove`].
///
/// **The text is the engine's, not the brick's.**  `prove` is handed the engine and returns a
/// `String`; nothing in its type says the string came from the engine.  So the engine closure
/// given to it records what the engine returned, and the brick's answer must be that text, byte
/// for byte, from exactly one engine call: a `prove` that returns a receipt it wrote (or edited)
/// itself is refused.
pub fn receipt(b: &dyn BrickProof, sabotage: Option<usize>) -> Result<String, Failure> {
    let registry = registry(&[b]).map_err(|e| refusal(format!("registration: {e}")))?;
    let specs = registry.specs(b.name());
    let mut produced: Vec<String> = Vec::new();
    let text = b.prove(sabotage, &mut |jobs: &[Job<'_>]| {
        let out = brick::gen_brick(&limits(), jobs, &specs)?;
        produced.push(out.clone());
        Ok(out)
    })?;
    if produced.len() != 1 || produced[0] != text {
        return Err(refusal(format!(
            "the receipt `prove` returned is not the text of the engine ({} engine call(s)): a brick may not write its own receipt",
            produced.len()
        )));
    }
    Ok(text)
}

/// `hnlf-sha256:<hex>` of a flat netlist: the module digest of a brick whose module is the top.
pub fn module_digest(net: &FlatNetlist) -> Result<String, String> {
    let bytes = hnl_flat::write(net).map_err(|e| format!("cannot write the netlist: {e:?}"))?;
    Ok(hnl_flat::identity(&bytes))
}

/// The module digest of every registered parameter set of `b`, `(module name, digest)`.
pub fn module_digests(b: &dyn BrickProof) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for s in b.sets() {
        let net = b.build(&s.params)?;
        out.push((s.module.clone(), module_digest(&net)?));
    }
    Ok(out)
}
