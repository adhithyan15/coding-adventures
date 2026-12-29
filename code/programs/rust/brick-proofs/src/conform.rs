//! # `conform`: is this brick *validated*? (ING05 section 2.14)
//!
//! A brick is tagged **validated** only if a machine can answer "yes" to every row of a checklist
//! without a human reading anything.  Think of a pilot's pre-flight checklist: each line is a
//! yes/no question, and a "no" says *which* line, so the fix is obvious.  This module is that
//! checklist.  Every failure is a [`Reason`] with a **name** (`model-imports-builder`,
//! `control-missing`, ...) and a detail, and a test asserts the name, never only "it failed".
//!
//! ```text
//!   row 1  builder, registration (all bricks together), injective       registration, module-name, params-accepted
//!          module names, typed errors
//!   row 2  independence: no builder in the model, nothing hidden, the   model-imports-builder, model-imports-hidden,
//!          listed model files ARE the files on disk, no model in the    model-files-mismatch, model-in-brick,
//!          builder's file, no manifest edge (transitive), the file      manifest-edge, model-files, spec-digest
//!          list is the import set, the spec digest, the brick-models     model-crate-layout, index-stale
//!          crate has no other crate root (fixed lib.rs, manifest tables
//!          allow-listed, no build.rs), brick-proofs has no sibling module,
//!          the brick's use-roots are allow-listed
//!   row 3  contracts/<name>.md (every section non-empty) + provenance    contract-missing, contract-incomplete,
//!                                                                         contract-not-pending
//!   row 4  prove() produces the declared obligations (at least the      prove-failed, obligation-missing,
//!          minimum for its kind and role), matching the registration,    registry-mismatch, netlist-not-built
//!          about the module build() returns (digest computed here)
//!   row 5  an engine control per row; every model sabotage is rejected  control-missing, sabotage-accepted,
//!          by a counterexample for every parameter set, on build()'s     sabotage-not-run, netlist-not-built,
//!          netlist; (5c) every single-cell mutant of every registered     sweep-survivor, sweep-not-run,
//!          instance is killed or equivalent, none only under Env/Inv      sweep-constrained-equivalent,
//!          unless the brick says why, twins swept with enumeration        sweep-not-enumerated
//!   row 6  a real instance and a twin enumerated over the full domain   no-real-instance, no-twin, twin-not-enumerated,
//!          (a brick with no size parameter: one real set, enumerated)  parameterless-shape, exhaustive-not-full
//!          (6c) a /miter row collapses only where the brick declares   miter-collapsed
//!          it (the contract then says trivial-miter, and only then),
//!          its netlist has no cell, every set has an exhaustive row
//!          and a clean, fully enumerated sweep, and every wiring
//!          sabotage of the declaring sets is rejected
//!   row 7  the committed receipt is current; the versions table pins    receipt-missing, receipt-stale,
//!          it and holds no row for an unregistered brick                 lock-not-pinned, lock-transition, lock-stale
//!   row 8  Verilog votes (K5)                                            pending, never a pass
//!   row 9  README gates, changelog shard, coverage (repository gates)    pending, never a pass
//! ```
//!
//! Rows 1 to 7 are run for every brick, **all of them, even after a failure** (so one report lists
//! every problem), except where a row needs what an earlier failure took away (no receipt can be
//! compared if `prove` failed).  Row 5c, the single-cell sweep, runs on every registered instance; the named design
//! sabotage that ING05 2.14 also puts in row 5 is reported `pending` (5d).
//!
//! ## Threat model
//!
//! `conform` guards against honest mistakes, drift and the obvious ways around the rules.  It is
//! **not** a defence against an author who sets out to deceive it: that author can edit `conform`
//! itself, so code review is the backstop.  It refuses constructs it cannot see through (macros,
//! `#[path]`, `include*`, TOML escapes) instead of interpreting them, and every binding it reports
//! is a byte or digest equality it computed itself, never text the brick supplies.
//!
//! ## What `conform` does not do
//!
//! It checks that evidence *exists, is current and is shaped as promised*.  It does not make the
//! evidence stronger than the engine's own labels: a row is `checked` or `exhaustive`, and this
//! program never says more.

use crate::independence;
use crate::index::{self, Kind};
use crate::io;
use crate::kit::{self, BrickProof, Role, Rung};
use brick_kit::{check_transition, check_versions, parse_versions, Registry};
use coding_adventures_sha256::sha256_hex;
use hnl_flat::FlatNetlist;
use hw_proof::brick::{self, VerifiedClaim};
use std::collections::BTreeSet;
use std::fmt;
use std::path::PathBuf;

/// Where the program's files are.
#[derive(Clone, Debug)]
pub struct Ctx {
    /// The program directory (`receipts/`, `contracts/`, `brick-versions.lock`, `src/bricks/`).
    pub program_dir: PathBuf,
    /// The Rust packages root (`brick-models/`, `hnl-builder/`, ...), for the manifest scan and the
    /// model index.
    pub packages_root: PathBuf,
    /// The text of `brick-versions.lock` at the merge base, if the caller has it.
    pub versions_base: Option<String>,
}

impl Ctx {
    /// The layout of the repository: the program directory is `code/programs/rust/brick-proofs`.
    pub fn new(program_dir: PathBuf) -> Ctx {
        let packages_root = program_dir.join("../../../packages/rust");
        Ctx {
            program_dir,
            packages_root,
            versions_base: None,
        }
    }

    /// `receipts/<brick>.txt`.
    pub fn receipt_path(&self, brick: &str) -> PathBuf {
        self.program_dir
            .join("receipts")
            .join(format!("{brick}.txt"))
    }

    /// `contracts/<brick>.md`.
    pub fn contract_path(&self, brick: &str) -> PathBuf {
        self.program_dir
            .join("contracts")
            .join(format!("{brick}.md"))
    }

    /// `contracts/<brick>.warrant`.
    pub fn warrant_path(&self, brick: &str) -> PathBuf {
        self.program_dir
            .join("contracts")
            .join(format!("{brick}.warrant"))
    }

    /// `brick-versions.lock`.
    pub fn versions_path(&self) -> PathBuf {
        self.program_dir.join("brick-versions.lock")
    }
}

/// Why a brick is not validated.  Each variant is one named failure; [`Reason::name`] is the name
/// a test asserts and the command line prints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Row 1: the registration is refused, or a registered parameter set does not build.
    Registration(String),
    /// Row 1: a built module is not the registered module, or module names are not injective.
    ModuleName(String),
    /// Row 1: the builder accepted a parameter string it must refuse.
    ParamsAccepted(String),
    /// Row 2: a model file names a builder in code.
    ModelImportsBuilder(String),
    /// Row 2: a manifest edge between `brick-models` and a builder crate.
    ManifestEdge(String),
    /// Row 2: the model file list is not the set of files the model imports.
    ModelFiles(String),
    /// Row 2: a row's `spec` digest is not the digest over the model file list.
    SpecDigest(String),
    /// Row 2: a listed model file is not, byte for byte, the file in `brick-models` on disk.
    ModelFilesMismatch(String),
    /// Row 2: a model file pulls in code the file-list scan cannot see (`#[path]`, `include!`, a
    /// glob or aliased `crate`/`super` import, ...).
    ModelImportsHidden(String),
    /// Row 2: the brick's builder file defines or hides a model (it may only name `brick-models`).
    ModelInBrick(String),
    /// Row 2: the `brick-models` crate is not the crate whose files were hashed: a `lib.rs` that
    /// is not the fixed one, a `[lib]`, `[[bin]]`, `build` or non-path dependency in its
    /// manifest, a stray file under `src/`.
    ModelCrateLayout(String),
    /// Row 4/5: the netlist the claims (or the sabotage runs) are about is not the module
    /// `build(params)` returns.
    NetlistNotBuilt(String),
    /// Row 3: `contracts/<name>.md` is absent or unreadable.
    ContractMissing(String),
    /// Row 3: a required section or provenance line is absent.
    ContractIncomplete(String),
    /// Row 3: no `.warrant` file and the contract does not say `contract: pending`.
    ContractNotPending,
    /// Row 4: `prove` failed, or its receipt is not readable.
    ProveFailed(String),
    /// Row 4: an obligation the brick declares is not a row the claim lists.
    ObligationMissing(String),
    /// Row 4: the claim differs from the registration (`brick-kit`'s comparison).
    RegistryMismatch(String),
    /// Row 5: no model sabotage is listed, or a row has no engine control.
    ControlMissing(String),
    /// Row 5: the engine accepted a deliberately wrong model.
    SabotageAccepted(String),
    /// Row 5: a model sabotage did not run to a verdict: `prove` refused, or the engine returned
    /// something other than a counterexample (a budget, a build error, "not implemented").
    SabotageNotRun(String),
    /// Row 5c: a single-cell mutant of a registered instance was neither killed by the brick's
    /// claims nor shown equivalent to the original under the claims' own `Env` and `Inv` (with a
    /// DRAT certificate the independent checker accepted).
    SweepSurvivor(String),
    /// Row 5c: the sweep could not be run to a verdict (the brick's `prove` never reached the
    /// engine, a claim ran on a netlist that is not `build(params)`, a registered parameter set
    /// has no claim to sweep, or the sweep itself was refused: a claim that fails on the
    /// unmutated netlist, a vacuous constraint, a catalogue too big to sweep).
    SweepNotRun(String),
    /// Row 5c: some single-cell mutants are equivalent **only under the claims' own `Env` and
    /// `Inv`**: the claims are narrower than the design at those cells.  The brick gave no
    /// justification for this parameter set ([`crate::kit::BrickProof::constrained_equivalents`]).
    SweepConstrainedEquivalent(String),
    /// Row 5c: a twin's sweep was not enumerated in full: some `(claim, mutant)` pair was solved
    /// by SAT alone.  The twin is the instance that carries the enumerated sweep (ING05 2.8); a
    /// real instance need not be enumerated.
    SweepNotEnumerated(String),
    /// Row 6c: a `/miter` row collapsed (VER18 6.6) without the brick declaring it, a declared
    /// collapse no longer happens, or a declaring brick lacks the evidence that stands in for the
    /// miter ([`crate::kit::BrickProof::collapsed_miter_reason`]).
    MiterCollapsed(String),
    /// Row 6: no parameter set has the role `real`.
    NoRealInstance,
    /// Row 6: no parameter set has the role `twin`.
    NoTwin,
    /// Row 4: an `exhaustive` row the minimum demands is not enumerated over the full domain
    /// (an environment or a don't-care restricted it).
    ExhaustiveNotFull(String),
    /// Row 6: a twin has no `exhaustive` row.
    TwinNotEnumerated(String),
    /// Row 7: `receipts/<name>.txt` is absent or unreadable.
    ReceiptMissing(String),
    /// Row 7: the committed receipt differs from the regenerated one.
    ReceiptStale(String),
    /// Row 7: `brick-versions.lock` does not pin the brick's current modules.
    LockNotPinned(String),
    /// Row 7: the transition from the merge-base table is refused.
    LockTransition(String),
    /// Row 7: `brick-versions.lock` has a row for a brick that is not registered.
    LockStale(String),
    /// Precondition: a generated index and its directory disagree.
    IndexStale(String),
    /// Row 6 (a brick that declares no size parameter): it must register exactly one parameter set.
    ParamlessShape(String),
    /// Row 6b (a time-dependent brick, ING05 2.10): a part of the pattern failed, is missing, or
    /// is not what the receipt's rows support.
    PatternFailed(String),
}

impl Reason {
    /// The stable name of the failure.
    pub fn name(&self) -> &'static str {
        match self {
            Reason::Registration(_) => "registration",
            Reason::ModuleName(_) => "module-name",
            Reason::ParamsAccepted(_) => "params-accepted",
            Reason::ModelImportsBuilder(_) => "model-imports-builder",
            Reason::ManifestEdge(_) => "manifest-edge",
            Reason::ModelFiles(_) => "model-files",
            Reason::SpecDigest(_) => "spec-digest",
            Reason::ModelFilesMismatch(_) => "model-files-mismatch",
            Reason::ModelImportsHidden(_) => "model-imports-hidden",
            Reason::ModelInBrick(_) => "model-in-brick",
            Reason::ModelCrateLayout(_) => "model-crate-layout",
            Reason::NetlistNotBuilt(_) => "netlist-not-built",
            Reason::ContractMissing(_) => "contract-missing",
            Reason::ContractIncomplete(_) => "contract-incomplete",
            Reason::ContractNotPending => "contract-not-pending",
            Reason::ProveFailed(_) => "prove-failed",
            Reason::ObligationMissing(_) => "obligation-missing",
            Reason::RegistryMismatch(_) => "registry-mismatch",
            Reason::ControlMissing(_) => "control-missing",
            Reason::SabotageAccepted(_) => "sabotage-accepted",
            Reason::SabotageNotRun(_) => "sabotage-not-run",
            Reason::SweepSurvivor(_) => "sweep-survivor",
            Reason::SweepNotRun(_) => "sweep-not-run",
            Reason::SweepConstrainedEquivalent(_) => "sweep-constrained-equivalent",
            Reason::SweepNotEnumerated(_) => "sweep-not-enumerated",
            Reason::MiterCollapsed(_) => "miter-collapsed",
            Reason::NoRealInstance => "no-real-instance",
            Reason::NoTwin => "no-twin",
            Reason::TwinNotEnumerated(_) => "twin-not-enumerated",
            Reason::ExhaustiveNotFull(_) => "exhaustive-not-full",
            Reason::ParamlessShape(_) => "parameterless-shape",
            Reason::ReceiptMissing(_) => "receipt-missing",
            Reason::ReceiptStale(_) => "receipt-stale",
            Reason::LockNotPinned(_) => "lock-not-pinned",
            Reason::LockTransition(_) => "lock-transition",
            Reason::LockStale(_) => "lock-stale",
            Reason::IndexStale(_) => "index-stale",
            Reason::PatternFailed(_) => "pattern-failed",
        }
    }

    /// The detail text (empty for a failure that needs none).
    pub fn detail(&self) -> &str {
        match self {
            Reason::NoRealInstance | Reason::NoTwin | Reason::ContractNotPending => "",
            Reason::Registration(d)
            | Reason::ModuleName(d)
            | Reason::ParamsAccepted(d)
            | Reason::ModelImportsBuilder(d)
            | Reason::ManifestEdge(d)
            | Reason::ModelFiles(d)
            | Reason::SpecDigest(d)
            | Reason::ModelFilesMismatch(d)
            | Reason::ModelImportsHidden(d)
            | Reason::ModelInBrick(d)
            | Reason::ModelCrateLayout(d)
            | Reason::NetlistNotBuilt(d)
            | Reason::ContractMissing(d)
            | Reason::ContractIncomplete(d)
            | Reason::ProveFailed(d)
            | Reason::ObligationMissing(d)
            | Reason::RegistryMismatch(d)
            | Reason::ControlMissing(d)
            | Reason::SabotageAccepted(d)
            | Reason::SabotageNotRun(d)
            | Reason::SweepSurvivor(d)
            | Reason::SweepNotRun(d)
            | Reason::SweepConstrainedEquivalent(d)
            | Reason::SweepNotEnumerated(d)
            | Reason::TwinNotEnumerated(d)
            | Reason::MiterCollapsed(d)
            | Reason::ExhaustiveNotFull(d)
            | Reason::ParamlessShape(d)
            | Reason::ReceiptMissing(d)
            | Reason::ReceiptStale(d)
            | Reason::LockNotPinned(d)
            | Reason::LockTransition(d)
            | Reason::LockStale(d)
            | Reason::IndexStale(d)
            | Reason::PatternFailed(d) => d,
        }
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.detail().is_empty() {
            write!(f, "{}", self.name())
        } else {
            write!(f, "{}: {}", self.name(), self.detail())
        }
    }
}

/// What `conform` found about one brick.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The brick's name.
    pub brick: String,
    /// The rows that passed, `"1 builder and registration"` and so on.
    pub passed: Vec<&'static str>,
    /// The failures, in row order.
    pub failures: Vec<Reason>,
    /// Lines that report evidence without deciding anything (the parts of the ING05 2.10
    /// pattern and the weakest rung among them).
    pub notes: Vec<String>,
    /// The rows that are reported but not decided here (K4, K5, repository gates).
    pub pending: Vec<&'static str>,
}

impl Report {
    /// Whether the brick is validated: no failure.
    pub fn validated(&self) -> bool {
        self.failures.is_empty()
    }

    /// The lines the command prints: one per passed row, failure and pending row.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for p in &self.passed {
            out.push(format!("conform: {}: pass: {p}", self.brick));
        }
        for n in &self.notes {
            out.push(format!("conform: {}: note: {n}", self.brick));
        }
        for p in &self.pending {
            out.push(format!("conform: {}: pending: {p}", self.brick));
        }
        for f in &self.failures {
            out.push(format!("conform: {}: FAIL {f}", self.brick));
        }
        out.push(format!(
            "conform: {}: {}",
            self.brick,
            if self.validated() {
                "validated"
            } else {
                "NOT validated"
            }
        ));
        out
    }

    fn row(&mut self, label: &'static str, found: Vec<Reason>) {
        if found.is_empty() {
            self.passed.push(label);
        } else {
            self.failures.extend(found);
        }
    }
}

/// The required sections of a contract (ING05 2.11).
pub const CONTRACT_SECTIONS: [&str; 7] = [
    "Assumes",
    "Guarantees",
    "Defined but unused",
    "Timing",
    "Reset state",
    "Provenance",
    "Named sabotage",
];

/// Run the checklist on one brick that is registered alone.  See [`conform_among`].
pub fn conform(b: &dyn BrickProof, ctx: &Ctx) -> Report {
    conform_among(b, &[b], ctx)
}

/// Run the checklist on `b`, one of the registered bricks `all` (the registry is built from every
/// brick together, so a slug or module-name collision between two bricks fails both).  See the
/// module documentation for the rows.
pub fn conform_among(b: &dyn BrickProof, all: &[&dyn BrickProof], ctx: &Ctx) -> Report {
    let mut r = Report {
        brick: b.name().to_string(),
        ..Report::default()
    };
    let (found, registry) = row1(b, all);
    r.row("1 builder, registration, module names, typed errors", found);
    r.row("2a independence of the model", row2_independence(b, ctx));
    r.row("3 contract and provenance", row3(b, ctx));
    // Row 6c reads both the receipt's claims and the sweeps of row 5c.
    let mut receipt_claims = None;
    // Rows 4 to 7 need the regenerated receipt.
    let generated = kit::receipt(b, None);
    match (&generated, &registry) {
        (Ok(text), Some(registry)) => {
            let (found, claims) = check_claims(b, registry, text);
            r.row("4 prove produces the declared obligations", found);
            r.row(
                "2b spec digest over the model files",
                check_spec_digest(b, text),
            );
            r.row("5a an engine control on every row", check_controls(text));
            r.row(
                if b.no_size_parameter() {
                    "6 no size parameter declared: one real set, enumerated"
                } else {
                    "6 a real instance and an enumerable twin"
                },
                check_roles(b, &claims),
            );
            let (found, notes) = row6b_pattern(b, &claims);
            if !found.is_empty() || !notes.is_empty() {
                r.row("6b the time-dependent pattern of ING05 2.10", found);
                r.notes.extend(notes);
            }
            r.row(
                "7a the committed receipt is current",
                row7_receipt(b, ctx, text),
            );
            receipt_claims = Some(claims);
        }
        (Err(f), _) => r.failures.push(Reason::ProveFailed(f.to_string())),
        (Ok(_), None) => {} // the registration failure is already reported
    }
    r.row("5b every model sabotage is rejected", row5_sabotage(b));
    if let Some(registry) = &registry {
        r.row(
            "7b brick-versions.lock pins the modules",
            row7_lock(b, all, ctx, registry),
        );
    }
    let (found, notes, sweeps) = row5c_sweep(b);
    r.row(
        "5c the single-cell sweep of every registered instance",
        found,
    );
    r.notes.extend(notes);
    if let Some(claims) = &receipt_claims {
        let mut found = check_collapsed_miters(b, claims, &sweeps);
        found.extend(check_collapsed_label(b, ctx));
        let (wiring, wiring_notes) = row6c_wiring(b);
        found.extend(wiring);
        r.notes.extend(wiring_notes);
        if found.is_empty() {
            for s in b.sets() {
                if let Some(why) = b.collapsed_miter_reason(&s.params) {
                    r.notes.push(format!(
                        "{}: the miter is trivial-miter (VER18 6.6), declared by the brick: {why}; the functional evidence is the exhaustive row",
                        s.params
                    ));
                }
            }
        }
        r.row(
            "6c no undeclared collapsed miter; a declared one is otherwise evidenced",
            found,
        );
    }
    r.pending
        .push("5d the named design sabotage (hand-written netlist bugs of the contract; not part of the K4 sweep; the wiring sabotages of a declared collapsed miter are required by row 6c)");
    r.pending.push("8 the Verilog votes (K5)");
    r.pending
        .push("9 README quality gates, changelog shard, coverage (repository gates)");
    r
}

/// Row 1.  `all` is every registered brick: the registry that must accept them is the one that
/// holds them together.
fn row1(b: &dyn BrickProof, all: &[&dyn BrickProof]) -> (Vec<Reason>, Option<Registry>) {
    let mut found = Vec::new();
    if let Err(e) = kit::registry(all) {
        found.push(Reason::Registration(format!(
            "the registry of all {} bricks refuses: {e}",
            all.len()
        )));
    }
    let registry = match kit::registry(&[b]) {
        Ok(g) => Some(g),
        Err(e) => {
            if found.is_empty() {
                found.push(Reason::Registration(e.to_string()));
            }
            None
        }
    };
    let sets = b.sets();
    for s in &sets {
        match b.build(&s.params) {
            Err(e) => found.push(Reason::Registration(format!(
                "the registered params {} do not build: {e}",
                s.params
            ))),
            Ok(net) if net.top != s.module => found.push(Reason::ModuleName(format!(
                "params {} build module {}, registered as {}",
                s.params, net.top, s.module
            ))),
            Ok(_) => {}
        }
    }
    let params: Vec<&str> = sets.iter().map(|s| s.params.as_str()).collect();
    let namer = |p: &str| b.build(p).map(|n| n.top).unwrap_or_default();
    if let Err(e) = brick_kit::check_module_names(&params, &namer) {
        found.push(Reason::ModuleName(e.to_string()));
    }
    for h in b.hostile() {
        if b.build(&h).is_ok() {
            found.push(Reason::ParamsAccepted(format!(
                "the builder accepted {:?}",
                h.chars().take(80).collect::<String>()
            )));
        }
    }
    (found, registry)
}

/// The brick's own model file name: `ripple-adder` has `ripple_adder.rs`.
pub fn own_model_file(b: &dyn BrickProof) -> String {
    format!("{}.rs", b.name().replace('-', "_"))
}

/// The directory of the models inside `brick-models`.
fn models_dir(ctx: &Ctx) -> PathBuf {
    ctx.packages_root
        .join("brick-models")
        .join("src")
        .join("models")
}

/// A model file name the brick lists must be one plain file name: no separator, no `..`.
fn plain_name(n: &str) -> bool {
    !n.is_empty()
        && n.ends_with(".rs")
        && !n.contains(['/', '\\', '\0'])
        && n != "mod.rs"
        && !n.starts_with('.')
}

/// Row 2, the independence half: the source scan, the binding of the listed files to the files on
/// disk, the manifest edges and the file list.
fn row2_independence(b: &dyn BrickProof, ctx: &Ctx) -> Vec<Reason> {
    let mut found = Vec::new();
    let files = b.model_files();
    for (name, text) in &files {
        let names = independence::builder_names(text);
        if !names.is_empty() {
            found.push(Reason::ModelImportsBuilder(format!(
                "{name} names {}",
                names.join(", ")
            )));
        }
        for h in independence::hidden_imports(name, text) {
            found.push(Reason::ModelImportsHidden(format!("{name}: {h}")));
        }
    }
    match independence::check_file_list(&own_model_file(b), &files) {
        Ok(()) => {}
        Err(e) => found.push(Reason::ModelFiles(match e {
            independence::FileListError::OwnFileMissing(n) => {
                format!("the brick's own model file {n} is not listed")
            }
            independence::FileListError::NotCovered(n) => {
                format!("{n} is imported but not listed, so editing it would not change the claim")
            }
            independence::FileListError::NotImported(n) => {
                format!("{n} is listed but no listed file imports it")
            }
        })),
    }
    found.extend(check_model_files_on_disk(b, ctx));
    found.extend(check_brick_source(b, ctx));
    found.extend(check_models_crate(ctx));
    found.extend(check_proofs_crate(ctx));
    found.extend(check_allowed_crates(ctx));
    match manifest_edges(ctx) {
        Ok(edges) => {
            for e in edges {
                found.push(Reason::ManifestEdge(format!(
                    "{} depends on {}",
                    e.from, e.to
                )));
            }
        }
        Err(e) => found.push(Reason::ManifestEdge(e)),
    }
    found
}

/// Row 2, the binding (public for tests): the text a brick lists as its model files is only the
/// brick's word for what its model is, and `prove` feeds that same text into the claim, so a
/// comparison of the brick with itself proves nothing.  Every listed file is read from
/// `brick-models/src/models/` under `ctx.packages_root` and must be **byte for byte** what the
/// brick lists.
pub fn check_model_files_on_disk(b: &dyn BrickProof, ctx: &Ctx) -> Vec<Reason> {
    let dir = models_dir(ctx);
    let mut found = Vec::new();
    for (name, text) in b.model_files() {
        if !plain_name(&name) {
            found.push(Reason::ModelFilesMismatch(format!(
                "{name:?} is not a plain model file name"
            )));
            continue;
        }
        match io::read_text(&dir.join(&name)) {
            Err(e) => found.push(Reason::ModelFilesMismatch(format!(
                "{name} cannot be read from brick-models: {e}"
            ))),
            Ok(disk) if disk != text => found.push(Reason::ModelFilesMismatch(format!(
                "{name} as the brick lists it ({} bytes) is not the file in brick-models ({} bytes)",
                text.len(),
                disk.len()
            ))),
            Ok(_) => {}
        }
    }
    found
}

/// Row 2 (public for tests): the brick's builder file (`src/bricks/<name>.rs`) must not define a
/// model.  The model lives in `brick-models`, where the independence checks look at it; one
/// written next to the builder would be checked by nothing.
pub fn check_brick_source(b: &dyn BrickProof, ctx: &Ctx) -> Vec<Reason> {
    let file = own_model_file(b);
    let stem = file.strip_suffix(".rs").unwrap_or(&file);
    let path = ctx.program_dir.join("src").join("bricks").join(&file);
    match io::read_text(&path) {
        Err(e) => vec![Reason::ModelInBrick(format!(
            "the brick's source file cannot be scanned: {e}"
        ))],
        Ok(text) => independence::brick_source_problems(stem, &text)
            .into_iter()
            .map(|m| Reason::ModelInBrick(format!("{}: {m}", io::show(&path))))
            .collect(),
    }
}

/// The exact code of `brick-models/src/lib.rs` (comments and whitespace aside).  The file is
/// short and fixed on purpose: any `mod`, `#[path]`, `include!`, macro or re-export beyond these
/// is a way to make cargo compile a different `models` than the files conform hashed, so the
/// simplest exact rule is equality, not a scan for what to forbid.
pub const MODELS_LIB_CODE: &str = "#![forbid(unsafe_code)] pub mod capabilities; pub mod models;";

/// Row 2, the crate that holds the models (public for tests): `src/lib.rs` is exactly
/// [`MODELS_LIB_CODE`]; `src/` holds nothing but `lib.rs`, `capabilities.rs` (scanned for hidden
/// code) and `models/` (whose `mod.rs` is index-checked, and whose entries are all regular
/// files); and the manifest has no `[lib]`, `[[bin]]`, `[[example]]`, `[[test]]`, `[[bench]]` or
/// `build`, and no dependency that is not a path or workspace dependency.
pub fn check_models_crate(ctx: &Ctx) -> Vec<Reason> {
    let krate = ctx.packages_root.join("brick-models");
    let bad = Reason::ModelCrateLayout;
    let mut found = Vec::new();
    // the manifest
    match io::read_text(&krate.join("Cargo.toml")) {
        Err(e) => found.push(bad(format!("Cargo.toml: {e}"))),
        Ok(text) => {
            for p in independence::manifest_layout_problems(&text) {
                found.push(bad(format!("Cargo.toml: {p}")));
            }
            match independence::parse_manifest(&text) {
                Err(e) => found.push(bad(format!("Cargo.toml: {e}"))),
                Ok(m) => {
                    for d in m.deps {
                        if d.path.is_none() && !d.workspace {
                            found.push(bad(format!(
                                "Cargo.toml depends on {} by version or git: only path dependencies are walked",
                                d.key
                            )));
                        }
                    }
                }
            }
        }
    }
    // the crate root: `src` is a real directory, and no build script sits where cargo finds it
    match io::list_all(&krate) {
        Err(e) => found.push(bad(e)),
        Ok(entries) => {
            for (name, kind) in &entries {
                if name == "build.rs" {
                    found.push(bad(
                        "build.rs at the crate root is compiled and run by cargo".to_string(),
                    ));
                }
                if name == "src" && *kind != io::Kind::Dir {
                    found.push(bad("src is not a real directory".to_string()));
                }
            }
        }
    }
    // src/
    let src = krate.join("src");
    match io::list_all(&src) {
        Err(e) => found.push(bad(e)),
        Ok(entries) => {
            for (name, kind) in entries {
                let ok = match name.as_str() {
                    "lib.rs" | "capabilities.rs" => kind == io::Kind::File,
                    "models" => kind == io::Kind::Dir,
                    _ => false,
                };
                if !ok {
                    found.push(bad(format!(
                        "src/{name} is not one of lib.rs, capabilities.rs, models/ (a real file or directory)"
                    )));
                }
            }
        }
    }
    // lib.rs: the exact code
    match io::read_text(&src.join("lib.rs")) {
        Err(e) => found.push(bad(format!("src/lib.rs: {e}"))),
        Ok(text) => {
            let code = independence::code_text(&text);
            if code != independence::code_text(MODELS_LIB_CODE) {
                found.push(bad(format!(
                    "src/lib.rs is not exactly `{MODELS_LIB_CODE}` (found `{}`)",
                    code.chars().take(160).collect::<String>()
                )));
            }
        }
    }
    // capabilities.rs: generated, and not a place to hide anything
    if let Ok(text) = io::read_text(&src.join("capabilities.rs")) {
        for h in independence::hidden_imports("capabilities.rs", &text) {
            found.push(bad(format!("src/capabilities.rs: {h}")));
        }
    }
    // models/: every entry a regular file, mod.rs the generated index of the rest
    let dir = src.join("models");
    match io::list_files(&dir) {
        Err(e) => found.push(bad(e)),
        Ok(files) => match index::modules_of(&files) {
            Err(e) => found.push(bad(e.to_string())),
            Ok(set) => {
                let r = io::read_text(&dir.join("mod.rs"))
                    .and_then(|t| index::check(Kind::Models, &t, &set).map_err(|e| e.to_string()));
                if let Err(e) = r {
                    found.push(Reason::IndexStale(format!(
                        "brick-models models/mod.rs: {e}"
                    )));
                }
            }
        },
    }
    found
}

/// The modules of `brick-proofs` itself: a model written in a sibling module (`src/shared.rs`
/// with `use crate::shared::...` in the brick) would not be a model file and would not be hashed,
/// so a module that is not in this list cannot be added silently.  (The brick's own `use` roots
/// are refused by `brick_source_problems`; this is the second lock.)
pub const PROOFS_MODULES: [&str; 10] = [
    "lib.rs",
    "main.rs",
    "cli.rs",
    "conform.rs",
    "chip.rs",
    "independence.rs",
    "index.rs",
    "io.rs",
    "kit.rs",
    "git.rs",
];

/// Row 2, the crate that proves (public for tests): `src/` holds exactly known modules (files
/// from [`PROOFS_MODULES`] and the directory `bricks/`, none a link), and `src/bricks/` holds
/// only `.rs` files.
pub fn check_proofs_crate(ctx: &Ctx) -> Vec<Reason> {
    let bad = Reason::ModelCrateLayout;
    let src = ctx.program_dir.join("src");
    let mut found = Vec::new();
    match io::list_all(&src) {
        Err(e) => found.push(bad(e)),
        Ok(entries) => {
            for (name, kind) in entries {
                let ok = if name == "bricks" {
                    kind == io::Kind::Dir
                } else {
                    kind == io::Kind::File && PROOFS_MODULES.contains(&name.as_str())
                };
                if !ok {
                    found.push(bad(format!(
                        "brick-proofs src/{name} is not a known module ({}, bricks/): a model could hide there",
                        PROOFS_MODULES.join(", ")
                    )));
                }
            }
        }
    }
    // no module of this crate (except the brick files, scanned by `brick_source_problems`)
    // implements a specification
    for m in PROOFS_MODULES.iter().copied().chain(["bricks/mod.rs"]) {
        if let Ok(text) = io::read_text(&src.join(m)) {
            for p in independence::model_impls(&text) {
                found.push(Reason::ModelInBrick(format!("brick-proofs src/{m}: {p}")));
            }
        }
    }
    match io::list_all(&src.join("bricks")) {
        Err(e) => found.push(bad(e)),
        Ok(entries) => {
            for (name, kind) in entries {
                if kind != io::Kind::File || !name.ends_with(".rs") {
                    found.push(bad(format!(
                        "brick-proofs src/bricks/{name} is not a regular .rs file"
                    )));
                }
            }
        }
    }
    found
}

/// How many directories one scan of `brick-kit/src` may enter: with the 512-file and depth-8 limits
/// this bounds the whole walk, since a tree of empty directories adds no file to count.
const MAX_SCAN_DIRS: usize = 256;

/// The `.rs` files under `dir`, recursively (at most 512 files, 256 directories, depth 8); a link or
/// an odd entry is an `Err`.  `dirs` counts every directory entered, across the whole walk.
fn rust_files(
    dir: &std::path::Path,
    depth: usize,
    dirs: &mut usize,
    out: &mut Vec<PathBuf>,
) -> Result<(), String> {
    *dirs += 1;
    if depth > 8 || out.len() > 512 || *dirs > MAX_SCAN_DIRS {
        return Err(format!(
            "{} is nested or large beyond the scan",
            io::show(dir)
        ));
    }
    for (name, kind) in io::list_all(dir)? {
        match kind {
            io::Kind::File if name.ends_with(".rs") => out.push(dir.join(&name)),
            io::Kind::File => {}
            io::Kind::Dir => rust_files(&dir.join(&name), depth + 1, dirs, out)?,
            io::Kind::Other => {
                return Err(format!(
                    "{} holds {name:?}, which is not a file or directory",
                    io::show(dir)
                ))
            }
        }
    }
    Ok(())
}

/// Row 2, the crates a brick file may import from besides `brick-models` (public for tests):
/// a model written there would be named by a `use` the allow-list permits.  So (1) no `hnl-*`
/// crate reaches `hw-proof` (they could not then implement `Spec`), and (2) no source file of
/// `brick-kit` implements `Spec` or `Pred` (it depends on `hw-proof` already).
pub fn check_allowed_crates(ctx: &Ctx) -> Vec<Reason> {
    let mut found = Vec::new();
    let read = |p: &std::path::Path| -> Result<Option<String>, String> {
        if io::exists(p) {
            io::read_text(p).map(Some)
        } else {
            Ok(None)
        }
    };
    match io::list_dirs(&ctx.packages_root) {
        Err(e) => found.push(Reason::ModelCrateLayout(e)),
        Ok(dirs) => {
            for d in dirs.into_iter().filter(|d| d.starts_with("hnl-")) {
                let dir = ctx.packages_root.join(&d);
                if !io::exists(&dir.join("Cargo.toml")) {
                    continue;
                }
                match independence::reachable(&dir, &ctx.packages_root, &read) {
                    Err(e) => found.push(Reason::ModelCrateLayout(format!("{d}: {e}"))),
                    Ok(names) => {
                        if names.iter().any(|n| n == "hw-proof" || n == "hw_proof") {
                            found.push(Reason::ModelInBrick(format!(
                                "{d} reaches hw-proof: a brick may import from it, so it could hold a model"
                            )));
                        }
                    }
                }
            }
        }
    }
    let kit = ctx.packages_root.join("brick-kit/src");
    if io::exists(&kit) {
        let mut files = Vec::new();
        match rust_files(&kit, 0, &mut 0, &mut files) {
            Err(e) => found.push(Reason::ModelCrateLayout(e)),
            Ok(()) => {
                for f in files {
                    match io::read_text(&f) {
                        Err(e) => found.push(Reason::ModelCrateLayout(e)),
                        Ok(text) => {
                            for p in independence::model_impls(&text) {
                                found.push(Reason::ModelInBrick(format!("{}: {p}", io::show(&f))));
                            }
                        }
                    }
                }
            }
        }
    }
    found
}

/// Every builder crate directory name under `packages_root`: `hnl-builder` and each `hnl-bricks-*`.
fn builder_crates(ctx: &Ctx) -> Result<Vec<String>, String> {
    let mut out = vec!["hnl-builder".to_string()];
    for d in io::list_dirs(&ctx.packages_root)? {
        if d.starts_with("hnl-bricks-") {
            out.push(d);
        }
    }
    Ok(out)
}

/// The forbidden manifest edges under `ctx.packages_root`.  `brick-models`'s own manifest must
/// exist.  Path dependencies are followed **transitively** (a crate that reaches a builder through
/// another crate is still an edge), and a dependency is known by its key, its `package = "..."`
/// and the directory its `path` names.  The builder crates are `hnl-builder` and every
/// `hnl-bricks-*` directory; one that is not there (a later family) is skipped.
pub fn manifest_edges(ctx: &Ctx) -> Result<Vec<independence::Edge>, String> {
    let read = |p: &std::path::Path| -> Result<Option<String>, String> {
        if io::exists(p) {
            io::read_text(p).map(Some)
        } else {
            Ok(None)
        }
    };
    let models = ctx.packages_root.join("brick-models");
    if read(&models.join("Cargo.toml"))?.is_none() {
        return Err(format!(
            "{} does not exist",
            io::show(&models.join("Cargo.toml"))
        ));
    }
    let mut edges = Vec::new();
    for name in independence::reachable(&models, &ctx.packages_root, &read)? {
        if independence::is_builder_crate(&name) {
            edges.push(independence::Edge {
                from: "brick-models".to_string(),
                to: name,
            });
        }
    }
    for name in builder_crates(ctx)? {
        let dir = ctx.packages_root.join(&name);
        // a builder family that is not in this checkout (yet) has nothing to scan
        if !io::exists(&dir.join("Cargo.toml")) {
            continue;
        }
        if independence::reachable(&dir, &ctx.packages_root, &read)?.contains("brick-models") {
            edges.push(independence::Edge {
                from: name,
                to: "brick-models".to_string(),
            });
        }
    }
    Ok(edges)
}

/// Row 3.
fn row3(b: &dyn BrickProof, ctx: &Ctx) -> Vec<Reason> {
    let path = ctx.contract_path(b.name());
    if !io::exists(&path) {
        return vec![Reason::ContractMissing(format!(
            "{} does not exist",
            io::show(&path)
        ))];
    }
    let text = match io::read_text(&path) {
        Ok(t) => t,
        Err(e) => return vec![Reason::ContractMissing(e)],
    };
    let mut found = Vec::new();
    // Each `## Heading` and the text up to the next one.
    let mut sections: Vec<(&str, bool)> = Vec::new();
    for l in text.lines() {
        if let Some(h) = l.strip_prefix("## ") {
            sections.push((h.trim(), false));
        } else if let Some(last) = sections.last_mut() {
            // Text is a line that says something: not blank, not a placeholder (`-`, TBD, TODO).
            let t = l.trim();
            let placeholder = t.is_empty()
                || t == "-"
                || t.eq_ignore_ascii_case("tbd")
                || t.eq_ignore_ascii_case("todo");
            last.1 |= !placeholder;
        }
    }
    for s in CONTRACT_SECTIONS {
        match sections.iter().find(|(h, _)| *h == s) {
            None => found.push(Reason::ContractIncomplete(format!("no `## {s}` section"))),
            Some((_, false)) => found.push(Reason::ContractIncomplete(format!(
                "the `## {s}` section is empty"
            ))),
            Some(_) => {}
        }
    }
    let line_of = |key: &str| -> Option<String> {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    match (line_of("builder:"), line_of("model:")) {
        (Some(x), Some(y)) if x != y => {}
        (Some(_), Some(_)) => found.push(Reason::ContractIncomplete(
            "the builder and the model have the same provenance".to_string(),
        )),
        _ => found.push(Reason::ContractIncomplete(
            "provenance needs `builder:` and `model:` lines".to_string(),
        )),
    }
    if !io::exists(&ctx.warrant_path(b.name()))
        && !text.lines().any(|l| l.trim() == "contract: pending")
    {
        found.push(Reason::ContractNotPending);
    }
    found
}

/// Row 4 (public so a test can feed it a receipt and a registry that disagree): parse and verify the receipt, compare it with the registration, and check the declared
/// obligations.  Returns the verified claims for the later rows.
pub fn check_claims(
    b: &dyn BrickProof,
    registry: &Registry,
    text: &str,
) -> (Vec<Reason>, Vec<VerifiedClaim>) {
    let parsed = brick::parse_receipt(text).and_then(|r| brick::verify_claims(&r));
    let claims = match parsed {
        Ok(c) => c,
        Err(e) => return (vec![Reason::ProveFailed(e.to_string())], Vec::new()),
    };
    let mut found = Vec::new();
    if let Err(e) = registry.compare_receipt(&claims) {
        found.push(Reason::RegistryMismatch(e.to_string()));
    }
    // The module the claims are about is the module `build` returns: a digest computed here,
    // from `build`, never the brick's word for it.  (A brick whose `prove` builds its jobs
    // from some other netlist than `build` proves a claim about a module nobody pinned.)
    for s in b.sets() {
        let Some(want) = built_digest(b, &s.params) else {
            continue; // row 1 says why `build` fails
        };
        for c in claims.iter().filter(|c| c.line.params == s.params) {
            let rows_differ = c.rows.iter().any(|r| r.module_sha != want);
            if c.line.module_sha != want || rows_differ {
                found.push(Reason::NetlistNotBuilt(format!(
                    "the claim for {} is about module {}, build({}) gives {want}",
                    s.params, c.line.module_sha, s.params
                )));
            }
        }
    }
    for s in b.sets() {
        let Ok(prefix) = kit::claim_id(b, &s.params) else {
            continue;
        };
        let listed: BTreeSet<&str> = claims
            .iter()
            .filter(|c| c.line.params == s.params)
            .flat_map(|c| c.line.requires.iter().map(String::as_str))
            .collect();
        // What the brick says it produces is not enough on its own (an empty list would pass
        // everything): a minimum follows from its kind and role.
        let minimum = minimum_obligations(b, &s);
        for o in &minimum {
            if !s.obligations.contains(o) {
                found.push(Reason::ObligationMissing(format!(
                    "{prefix}/{o} is required for this brick (kind and role) but the brick does not declare it"
                )));
            }
        }
        if s.obligations.is_empty() && minimum.is_empty() {
            found.push(Reason::ObligationMissing(format!(
                "{prefix} declares no obligation at all"
            )));
        }
        for o in &s.obligations {
            let id = format!("{prefix}/{o}");
            if !listed.contains(id.as_str()) {
                found.push(Reason::ObligationMissing(id));
            }
        }
    }
    (found, claims)
}

/// `hnlf-sha256:<hex>` of the module `build(params)` returns, computed here; `None` if it does
/// not build.
fn built_digest(b: &dyn BrickProof, params: &str) -> Option<String> {
    b.build(params)
        .ok()
        .and_then(|n| kit::module_digest(&n).ok())
}

/// The least a parameter set must declare and produce (ING05 2.14 item 4), from its kind and role.
///
/// * a combinational brick always has a `miter` row;
/// * it has an `exhaustive` row when it is a **twin** (its reason to exist) or its inputs fit the
///   enumeration bound of [`kit::limits`], because then there is no excuse for not enumerating;
/// * a sequential brick's minimum is read from its rows by `hw-proof` (the claim's own kind
///   check), so only a non-empty declaration is asked for here.
pub fn minimum_obligations(b: &dyn BrickProof, s: &kit::SetInfo) -> Vec<String> {
    if b.kind() != hw_proof::BrickKind::Comb {
        return Vec::new();
    }
    let mut out = vec!["miter".to_string()];
    let fits = b
        .build(&s.params)
        .is_ok_and(|n| n.input_bits() <= u64::from(kit::limits().enum_bits));
    if s.role == Role::Twin || fits {
        out.push("exhaustive".to_string());
    }
    out
}

/// The word after `key` in a row's text.
fn word_after<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let words: Vec<&str> = text.split(' ').collect();
    words.windows(2).find(|w| w[0] == key).map(|w| w[1])
}

/// Row 2, the digest half (public for tests): every row's `spec` is the digest over exactly the model files.
pub fn check_spec_digest(b: &dyn BrickProof, text: &str) -> Vec<Reason> {
    let files = b.model_files();
    let list: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(n, t)| (n.as_str(), t.as_bytes()))
        .collect();
    let source = match brick::spec_source_of_files(&list) {
        Ok(s) => s,
        Err(e) => return vec![Reason::SpecDigest(e.to_string())],
    };
    let want = sha256_hex(&source);
    // A `reset` row's `spec` digest also covers the intended initial value of every state bit
    // (so that editing `init` alone regenerates the row): the source, a `0xff`, then one byte per
    // flop.  Every flop of the kit is a `DFF_R`, which resets to 0, so the only init a brick may
    // state is all zeros, one byte per flop of **the netlist `build` returns for that set**.
    let mut reset_want: Vec<(String, String)> = Vec::new();
    for s in b.sets() {
        let (Ok(prefix), Ok(net)) = (kit::claim_id(b, &s.params), b.build(&s.params)) else {
            continue;
        };
        let mut bytes = source.clone();
        bytes.push(0xff);
        bytes.extend(std::iter::repeat_n(0u8, net.flops.len()));
        reset_want.push((format!("{prefix}/"), sha256_hex(&bytes)));
    }
    let mut found = Vec::new();
    for line in text.lines().filter(|l| l.starts_with("claim ")) {
        let id = line.split(' ').nth(1).unwrap_or("?");
        let digest = if word_after(line, "kind") == Some("reset") {
            // A reset row is bound to the initial state of one registered set; a row that names
            // no registered set has nothing to be compared with, and is a failure, not a pass
            // against the bare digest.
            match reset_want.iter().find(|(p, _)| id.starts_with(p.as_str())) {
                Some((_, d)) => d.as_str(),
                None => {
                    found.push(Reason::SpecDigest(format!(
                        "reset row {id} matches no registered parameter set"
                    )));
                    continue;
                }
            }
        } else {
            want.as_str()
        };
        if word_after(line, "spec") != Some(digest) {
            found.push(Reason::SpecDigest(format!(
                "row {id} has a spec digest that is not the digest of the model files"
            )));
        }
    }
    found
}

/// Row 5, the engine control on every row of the receipt (public for tests).
pub fn check_controls(text: &str) -> Vec<Reason> {
    let mut found = Vec::new();
    for line in text.lines().filter(|l| l.starts_with("claim ")) {
        let id = line.split(' ').nth(1).unwrap_or("?");
        let control = word_after(line, "control");
        let index = word_after(line, "control-index");
        let ok = matches!(control, Some("sat" | "killed" | "sat-reset-network"))
            && index.is_some_and(|i| i.parse::<u64>().is_ok());
        if !ok {
            found.push(Reason::ControlMissing(format!(
                "row {id} carries no engine control and control index"
            )));
        }
    }
    found
}

/// Row 5c, the sweep (ING05 2.8 items 2 and 3): **every** single-cell mutation of **every**
/// registered instance of the brick, real and twin alike, run through the brick's own claims; each
/// mutant must be killed (a counterexample the engine replays) or be shown equivalent to the
/// original under the claims' own `Env` and `Inv` (a miter, UNSAT, with a DRAT certificate that
/// `drat-check` accepted).  A survivor is `sweep-survivor`; a sweep that cannot be run is
/// `sweep-not-run`, never a pass.
///
/// ```text
///   b.prove(None, engine)  --jobs-->  per registered parameter set: its claims and its netlist
///                                       |  (the netlist is compared with build(params) first)
///                                       v
///                       hw_proof::sweep::sweep(net, claims)  = SAT miter on the REAL instance,
///                                                              plus enumeration where small
/// ```
///
/// The brick's `prove` is the one place that knows which claims a brick makes; calling it with an
/// engine that sweeps instead of proving reuses exactly those claims, so a brick cannot sweep a
/// different set of claims than it gives the receipt.  The engine closure ends the run with a
/// refusal (the same trick as row 5b), which is why `prove`'s own `Err` is not a failure here.
///
/// **Scope, stated.**  Every mutant is run through **every** claim of the parameter set the
/// engine can run on it: the `comb-equiv` and `step-equiv` miters and the `reset`, `invariant`
/// and `bmc` claims (a step claim whose `Env` excludes reset cannot see a reset fault; the
/// reset claim kills it).  `refine` and the second form of `reset` cannot be run on a mutant;
/// they are named in the notes, and then no mutant is called equivalent.
///
/// **What the gate is made of.**  Survivors alone are a weak gate: with the engine's own check a
/// survivor is only a budget `undecided` or an engine disagreement, so a pass says the claims
/// hold on every mutant and the solver finished.  The information is the kill count (printed as
/// `killed of total`) and the number of mutants equivalent **only under `Env`/`Inv`**: each is
/// a cell where the claims are narrower than the design.  That count must be zero
/// (`sweep-constrained-equivalent`) unless the brick states, for that parameter set, why
/// ([`crate::kit::BrickProof::constrained_equivalents`], a required method with no default).
/// A twin must also have been enumerated in full (`sweep-not-enumerated`); a real instance is
/// swept by SAT, and enumerated as well only where the work cap allows.
fn row5c_sweep(b: &dyn BrickProof) -> (Vec<Reason>, Vec<String>, Vec<SweepSummary>) {
    let sets = b.sets();
    let want: Vec<(String, Option<String>)> = sets
        .iter()
        .map(|s| {
            (
                kit::claim_id(b, &s.params).unwrap_or_default(),
                built_digest(b, &s.params),
            )
        })
        .collect();
    let cfg = hw_proof::sweep::SweepConfig {
        limits: kit::limits(),
        ..hw_proof::sweep::SweepConfig::default()
    };
    let mut found = Vec::new();
    let mut notes = Vec::new();
    let mut sweeps = Vec::new();
    let mut called = false;
    let result = b.prove(None, &mut |jobs: &[hw_proof::Job<'_>]| {
        called = true;
        for (k, set) in sets.iter().enumerate() {
            let mine: Vec<&hw_proof::Job<'_>> = jobs
                .iter()
                .filter(|j| {
                    let id = j.claim.id();
                    let p = want[k].0.as_str();
                    !p.is_empty()
                        && (id == p || id.strip_prefix(p).is_some_and(|r| r.starts_with('/')))
                })
                .collect();
            let role = match set.role {
                Role::Real => "real",
                Role::Twin => "twin",
            };
            let Some(first) = mine.first() else {
                found.push(Reason::SweepNotRun(format!(
                    "{} ({role}): the brick's prove gives no claim for this parameter set",
                    set.params
                )));
                continue;
            };
            if want[k].1.is_none()
                || mine
                    .iter()
                    .any(|j| kit::module_digest(j.net).ok() != want[k].1)
            {
                found.push(Reason::SweepNotRun(format!(
                    "{} ({role}): the claims run on a netlist that is not build({})",
                    set.params, set.params
                )));
                continue;
            }
            let claims: Vec<&hw_proof::Claim<'_>> = mine.iter().map(|j| &j.claim).collect();
            match hw_proof::sweep::sweep(first.net, &claims, &cfg) {
                Err(f) => found.push(Reason::SweepNotRun(format!("{} ({role}): {f}", set.params))),
                Ok(report) => {
                    let all = report.score("all");
                    sweeps.push(SweepSummary {
                        params: set.params.clone(),
                        fully_enumerated: report.work.fully_enumerated(),
                        survivors: all.survivors,
                        equivalent: all.equivalent,
                    });
                    let (why, lines) = sweep_outcome_for(
                        &set.params,
                        role,
                        &report,
                        b.constrained_equivalents(&set.params)
                            .as_ref()
                            .map(|(n, why)| (*n, why.as_str())),
                        // a twin carries the enumerated sweep; so does the one real set of a
                        // brick that has no twin because it has no size
                        set.role == Role::Twin || b.no_size_parameter(),
                    );
                    found.extend(why);
                    notes.extend(lines);
                }
            }
        }
        Err(kit::refusal("sweep probe finished"))
    });
    if !called {
        let why = match result {
            Err(f) => f.to_string(),
            Ok(_) => "prove returned without running the engine".to_string(),
        };
        found.push(Reason::SweepNotRun(format!(
            "the brick's prove never reached the engine: {why}"
        )));
    }
    (found, notes, sweeps)
}

/// What row 6c needs to know about one finished sweep of row 5c.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SweepSummary {
    /// The parameter set swept.
    pub params: String,
    /// Every comb/step (claim, mutant) pair was enumerated as well as solved, and every mutant ran.
    pub fully_enumerated: bool,
    /// Mutants that survived.
    pub survivors: usize,
    /// Mutants equivalent to the original, in either scope.
    pub equivalent: usize,
}

/// Row 6c, the contract's label (public for tests): the `## Evidence` section of
/// `contracts/<name>.md` says `trivial-miter` **exactly** when some registered set declares a
/// collapsed miter.  A declaration the contract does not admit, and a label no declaration backs
/// (which row 6c would not have held to anything), both fail.
///
/// The two directions read differently, each to fail closed.  A declaration is admitted only by
/// the backticked token `` `trivial-miter` `` (so a passing remark such as "not a trivial-miter"
/// does not admit it); an undeclared brick fails on any mention, backticked or not.
pub fn check_collapsed_label(b: &dyn BrickProof, ctx: &Ctx) -> Vec<Reason> {
    let declares = b
        .sets()
        .iter()
        .any(|s| b.collapsed_miter_reason(&s.params).is_some());
    let path = ctx.contract_path(b.name());
    // A missing or unreadable contract labels nothing; row 3 reports the file itself.
    let text = io::read_text(&path).unwrap_or_default();
    let mut in_evidence = false;
    let (mut labelled, mut mentioned) = (false, false);
    for l in text.lines() {
        if let Some(h) = l.strip_prefix("## ") {
            in_evidence = h.trim() == "Evidence";
        } else if in_evidence {
            labelled |= l.contains("`trivial-miter`");
            mentioned |= l.contains("trivial-miter");
        }
    }
    match (declares, if declares { labelled } else { mentioned }) {
        (true, false) => vec![Reason::MiterCollapsed(format!(
            "the brick declares a collapsed miter, so the `## Evidence` section of {} must say `trivial-miter` (backticked), and does not",
            io::show(&path)
        ))],
        (false, true) => vec![Reason::MiterCollapsed(format!(
            "the `## Evidence` section of {} says `trivial-miter` and the brick declares no collapsed miter",
            io::show(&path)
        ))],
        _ => Vec::new(),
    }
}

/// One connection of a flat netlist that a wiring sabotage may rewire.
#[derive(Clone, Copy)]
enum Sink {
    /// Flop `k`'s `D`.
    D(usize),
    /// Flop `k`'s reset pin.
    R(usize),
    /// Flop `k`'s set pin.
    S(usize),
    /// Bit `k` of output port `j`.
    Out(usize, usize),
}

/// What one wiring sabotage writes: a new id for one sink, and for a swap for a second one.
type Edit = ((Sink, u32), Option<(Sink, u32)>);

/// Every **single-connection rewiring** and every **pairwise swap** of a netlist's wiring (public
/// for tests): the row-5d wiring sabotages, made by `conform` itself so that a brick cannot choose
/// weak ones.
///
/// ```text
///   sink                      sources
///   flop D, output bit        0, 1, every input bit, every flop Q
///   flop reset and set pins   0, 1, every input bit
/// ```
///
/// A clock id is never a source.  So a stage skipped, a pin wired straight through, two swapped
/// bits and a data input wired to an asynchronous reset are all in the list.  A flop `Q` is never
/// put on a reset or set pin, by a rewiring or by a swap: HNLF refuses that netlist
/// (`ResetNotStateIndependent`), so it could give no verdict.  Cell inputs are not sinks: row 6c
/// asks this only of a netlist with no cell.
///
/// The netlists are made one at a time, as the iterator is read.
pub fn wiring_sabotages(net: &FlatNetlist) -> impl Iterator<Item = (String, FlatNetlist)> + '_ {
    // each sink with the id it reads now
    let mut sinks: Vec<(Sink, u32)> = net
        .flops
        .iter()
        .enumerate()
        .map(|(k, f)| (Sink::D(k), f.d))
        .collect();
    for (j, port) in net.outputs.iter().enumerate() {
        sinks.extend(
            port.bits
                .iter()
                .enumerate()
                .map(|(k, &id)| (Sink::Out(j, k), id)),
        );
    }
    for (k, f) in net.flops.iter().enumerate() {
        sinks.extend(f.r.map(|id| (Sink::R(k), id)));
        sinks.extend(f.s.map(|id| (Sink::S(k), id)));
    }
    let name = move |s: Sink| match s {
        Sink::D(k) => format!("flop {k} D"),
        Sink::R(k) => format!("flop {k} R"),
        Sink::S(k) => format!("flop {k} S"),
        Sink::Out(j, k) => format!("{}[{k}]", net.outputs[j].name),
    };
    let clocks: BTreeSet<u32> = net.flops.iter().map(|f| f.clk).collect();
    let as_id = |n: u64| u32::try_from(n).unwrap_or(u32::MAX);
    let (flops_from, cells_from) = (as_id(net.first_flop_id()), as_id(net.first_cell_id()));
    let end_of = move |s: Sink| match s {
        Sink::R(_) | Sink::S(_) => flops_from,
        Sink::D(_) | Sink::Out(..) => cells_from,
    };
    let mut edits: Vec<Edit> = Vec::new();
    for &(s, now) in &sinks {
        let ids = (0..end_of(s)).filter(|id| !clocks.contains(id) && *id != now);
        edits.extend(ids.map(|id| ((s, id), None)));
    }
    for (i, &(a, x)) in sinks.iter().enumerate() {
        for &(c, y) in &sinks[i + 1..] {
            if x != y && y < end_of(a) && x < end_of(c) {
                edits.push(((a, y), Some((c, x))));
            }
        }
    }
    let write = |n: &mut FlatNetlist, (s, id): (Sink, u32)| match s {
        Sink::D(k) => n.flops[k].d = id,
        Sink::R(k) => n.flops[k].r = Some(id),
        Sink::S(k) => n.flops[k].s = Some(id),
        Sink::Out(j, k) => n.outputs[j].bits[k] = id,
    };
    edits.into_iter().map(move |(first, second)| {
        let mut m = net.clone();
        write(&mut m, first);
        let what = match second {
            None => format!("{} rewired to id {}", name(first.0), first.1),
            Some(other) => {
                write(&mut m, other);
                format!("{} swapped with {}", name(first.0), name(other.0))
            }
        };
        (what, m)
    })
}

/// Row 6c, the wiring sabotages of one parameter set against its claims (public so a test can
/// hand it claims that are too weak).  Every one of [`wiring_sabotages`] must get a
/// **counterexample** from at least one **functional** claim (kind step or comb), and `Ok` says
/// how many there were.  A `reset` claim among `claims` is not asked: it reads no model, so its
/// rejection says nothing about the function.  `Ok` from every functional claim is a survivor,
/// and a refusal or a budget is no verdict.  Both fail, as does a netlist with nothing to rewire.
pub fn check_wiring_sabotages(
    params: &str,
    net: &FlatNetlist,
    claims: &[&hw_proof::Claim<'_>],
) -> Result<usize, Reason> {
    let functional: Vec<&hw_proof::Claim<'_>> = claims
        .iter()
        .copied()
        .filter(|c| matches!(c.kind(), hw_proof::Kind::Step | hw_proof::Kind::Comb))
        .collect();
    let mut made = 0;
    let mut bad = Vec::new();
    for (name, m) in wiring_sabotages(net) {
        made += 1;
        let mut why = "every functional claim accepts it".to_string();
        let rejected = functional.iter().any(|c| {
            match hw_proof::prove(c, &m, &kit::limits()) {
                Err(hw_proof::Failure::Counterexample(_)) => return true,
                Err(other) => why = format!("no verdict: {other}"),
                Ok(_) => {}
            }
            false
        });
        if !rejected {
            bad.push(format!("{name} ({why})"));
        }
    }
    if made == 0 {
        return Err(Reason::MiterCollapsed(format!(
            "{params}: no wiring sabotage could be made, so none was rejected"
        )));
    }
    if bad.is_empty() {
        return Ok(made);
    }
    Err(Reason::MiterCollapsed(format!(
        "{params}: {} of {made} wiring sabotages are not rejected: {}{}",
        bad.len(),
        bad[..bad.len().min(3)].join("; "),
        if bad.len() > 3 { "; ..." } else { "" }
    )))
}

/// Row 6c, [`check_wiring_sabotages`] over every declaring set, with the claims the brick's own
/// `prove` hands the engine about the netlist `build` returns (public so a test can hand it a
/// brick whose claims are too weak).  Returns the failures and the report notes.  A declaring set
/// whose netlist has a cell is already refused by [`check_collapsed_miters`] and is not
/// sabotaged; one whose claim id or module digest cannot be computed fails here.
pub fn row6c_wiring(b: &dyn BrickProof) -> (Vec<Reason>, Vec<String>) {
    let mut found = Vec::new();
    let mut notes = Vec::new();
    let mut wanted: Vec<(String, String, String, FlatNetlist)> = Vec::new();
    for s in b.sets() {
        if b.collapsed_miter_reason(&s.params).is_none() {
            continue;
        }
        // a set that does not build is reported by `check_collapsed_miters`
        let Some(net) = b.build(&s.params).ok().filter(|n| n.cells.is_empty()) else {
            continue;
        };
        match (kit::claim_id(b, &s.params), kit::module_digest(&net)) {
            (Ok(id), Ok(digest)) => wanted.push((s.params.clone(), id, digest, net)),
            (Err(e), _) => found.push(Reason::MiterCollapsed(format!(
                "{}: the wiring sabotages did not run: the set has no claim id: {e}",
                s.params
            ))),
            (_, Err(e)) => found.push(Reason::MiterCollapsed(format!(
                "{}: the wiring sabotages did not run: the set's netlist has no digest: {e}",
                s.params
            ))),
        }
    }
    if wanted.is_empty() {
        return (found, notes);
    }
    let mut called = false;
    let _ = b.prove(None, &mut |jobs: &[hw_proof::Job<'_>]| {
        called = true;
        for (params, prefix, digest, net) in &wanted {
            let claims: Vec<&hw_proof::Claim<'_>> = jobs
                .iter()
                .filter(|j| {
                    let id = j.claim.id();
                    id == prefix
                        || id
                            .strip_prefix(prefix.as_str())
                            .is_some_and(|r| r.starts_with('/'))
                })
                .filter(|j| kit::module_digest(j.net).is_ok_and(|d| d == *digest))
                .map(|j| &j.claim)
                .collect();
            match check_wiring_sabotages(params, net, &claims) {
                Ok(n) => notes.push(format!(
                    "{params}: {n} wiring sabotages (single rewirings and swaps), each rejected with a counterexample"
                )),
                Err(why) => found.push(why),
            }
        }
        Err(kit::refusal("wiring sabotage probe finished"))
    });
    if !called {
        found.push(Reason::MiterCollapsed(
            "the wiring sabotages did not run: the brick's prove never reached the engine"
                .to_string(),
        ));
    }
    (found, notes)
}

/// Row 6c (public so a test can hand it altered rows and sweeps).  Per registered set, the
/// `/miter` row's own `collapsed` word must agree with the brick's
/// [`BrickProof::collapsed_miter_reason`]: an undeclared collapse and a stale (or empty)
/// declaration both fail.  Only `/miter` rows are read: a `reset` row is legitimately
/// `propagation-only`.
///
/// A set that declares a collapse must be **wiring and registers only**: `build(params)` has no
/// combinational cell (flops are allowed).
///
/// A brick that declares a collapse for any set gives up its miter as evidence, so **every**
/// registered set of it, real ones too, needs what stands in: a required row `method enumerated`,
/// `domain full`, labelled as checked against a native function (the engine writes that label
/// only for an unconstrained claim with a native form), and a sweep enumerated in full with no
/// survivor and no equivalent mutant.  A set with no sweep result at all fails too.
pub fn check_collapsed_miters(
    b: &dyn BrickProof,
    claims: &[VerifiedClaim],
    sweeps: &[SweepSummary],
) -> Vec<Reason> {
    let sets = b.sets();
    let mut found = Vec::new();
    let native_full = hw_proof::labels::label_token(hw_proof::labels::LABEL_ENUM_FULL);
    for s in &sets {
        let collapsed = claims
            .iter()
            .filter(|c| c.line.params == s.params)
            .flat_map(|c| c.rows.iter())
            .filter(|r| r.id.ends_with("/miter"))
            .find_map(|r| word_after(&r.text, "collapsed").filter(|w| *w != "no"));
        match (collapsed, b.collapsed_miter_reason(&s.params)) {
            (Some(how), None) => found.push(Reason::MiterCollapsed(format!(
                "{}: the miter row says `collapsed {how}` (trivial-miter, VER18 6.6) and the brick does not declare it",
                s.params
            ))),
            (None, Some(_)) => found.push(Reason::MiterCollapsed(format!(
                "{}: the brick declares a collapsed miter but no miter row of this set collapses: a stale declaration",
                s.params
            ))),
            (Some(_), Some(why)) if why.trim().is_empty() => found.push(Reason::MiterCollapsed(
                format!("{}: the brick declares a collapsed miter with an empty reason", s.params),
            )),
            _ => {}
        }
        if b.collapsed_miter_reason(&s.params).is_some() {
            match b.build(&s.params) {
                Ok(net) if net.cells.is_empty() => {}
                Ok(net) => found.push(Reason::MiterCollapsed(format!(
                    "{}: the brick declares a collapsed miter but its netlist has {} combinational cell(s); only wiring and registers may declare one",
                    s.params,
                    net.cells.len()
                ))),
                Err(e) => found.push(Reason::MiterCollapsed(format!(
                    "{}: the brick declares a collapsed miter and the set does not build: {e}",
                    s.params
                ))),
            }
        }
    }
    if !sets
        .iter()
        .any(|s| b.collapsed_miter_reason(&s.params).is_some())
    {
        return found;
    }
    for s in &sets {
        let exhaustive = claims
            .iter()
            .filter(|c| c.line.params == s.params)
            .flat_map(|c| c.rows.iter().filter(|r| c.line.requires.contains(&r.id)))
            .any(|r| {
                r.method == "enumerated"
                    && word_after(&r.text, "domain") == Some("full")
                    && word_after(&r.text, "label") == Some(native_full.as_str())
            });
        if !exhaustive {
            found.push(Reason::MiterCollapsed(format!(
                "{}: the brick declares a collapsed miter, so this set needs an `exhaustive` row (`method enumerated`, `domain full`, checked against the native function), and has none",
                s.params
            )));
        }
        let swept = sweeps.iter().find(|w| w.params == s.params);
        if !swept.is_some_and(|w| w.fully_enumerated && w.survivors == 0 && w.equivalent == 0) {
            found.push(Reason::MiterCollapsed(format!(
                "{}: the brick declares a collapsed miter, so this set needs a sweep enumerated in full with no survivor and no equivalent mutant ({})",
                s.params,
                swept.map_or_else(
                    || "it was not swept".to_string(),
                    |w| format!(
                        "fully enumerated: {}, survivors: {}, equivalent: {}",
                        w.fully_enumerated, w.survivors, w.equivalent
                    )
                )
            )));
        }
    }
    found
}

/// What one finished sweep means for the gate: the reasons (empty when it passes) and the lines
/// to print.
///
/// * a sweep with no mutant at all is `sweep-not-run` (nothing was tested);
/// * a survivor is `sweep-survivor`, with the first few named, and the kill count;
/// * a mutant equivalent only under the claims' own `Env`/`Inv` is
///   `sweep-constrained-equivalent`, unless `justification` (the brick's own statement for this
///   parameter set, [`crate::kit::BrickProof::constrained_equivalents`]: an expected count and a
///   reason) states exactly the observed count, in which case it is printed.  A statement with
///   another count, with an empty reason, or made when the observed count is 0 (a stale
///   waiver) is `sweep-constrained-equivalent` too;
/// * a twin whose sweep was not enumerated in full is `sweep-not-enumerated`.
///
/// Public so a test can hand it a sweep with a planted live mutant.
pub fn sweep_outcome(
    params: &str,
    role: &str,
    report: &hw_proof::sweep::SweepReport,
    justification: Option<(usize, &str)>,
) -> (Vec<Reason>, Vec<String>) {
    sweep_outcome_for(params, role, report, justification, role == "twin")
}

/// [`sweep_outcome`] with the enumeration obligation stated: `must_enumerate` is true for a twin
/// and for the one real set of a brick that declares no size parameter (it has no twin, so its
/// own sweep carries the enumeration; ING05 row 5c).
pub fn sweep_outcome_for(
    params: &str,
    role: &str,
    report: &hw_proof::sweep::SweepReport,
    justification: Option<(usize, &str)>,
    must_enumerate: bool,
) -> (Vec<Reason>, Vec<String>) {
    let mut found = Vec::new();
    let mut lines: Vec<String> = report
        .lines()
        .into_iter()
        .enumerate()
        .map(|(i, l)| {
            if i == 0 {
                format!("{params} ({role}): {l}")
            } else {
                l
            }
        })
        .collect();
    let all = report.score("all");
    if report.mutants.is_empty() {
        found.push(Reason::SweepNotRun(format!(
            "{params} ({role}): the catalogue has no edit, so nothing was swept"
        )));
        return (found, lines);
    }
    if !report.survivor_free() {
        let surv = report.survivors();
        let shown: Vec<String> = surv
            .iter()
            .take(3)
            .map(|(m, why)| format!("{m}: {why}"))
            .collect();
        found.push(Reason::SweepSurvivor(format!(
            "{params} ({role}): {} of {} mutants survive ({} killed of {}): {}{}",
            surv.len(),
            all.total,
            all.killed,
            all.total,
            shown.join("; "),
            if surv.len() > shown.len() {
                "; ..."
            } else {
                ""
            }
        )));
    }
    let constrained = report.equivalent_under_constraints_only();
    match justification {
        None if constrained > 0 => found.push(Reason::SweepConstrainedEquivalent(format!(
            "{params} ({role}): {constrained} of {} mutants are equivalent only under the claims' own Env/Inv ({} killed of {}): the claims are narrower than the design at those cells, and the brick gives no justification",
            all.total, all.killed, all.total
        ))),
        None => {}
        Some((stated, why)) if why.trim().is_empty() => {
            found.push(Reason::SweepConstrainedEquivalent(format!(
                "{params} ({role}): the brick states {stated} constrained equivalent(s) with an empty reason; observed {constrained}"
            )))
        }
        Some((stated, why)) if stated != constrained => {
            found.push(Reason::SweepConstrainedEquivalent(format!(
                "{params} ({role}): the brick states {stated} mutant(s) equivalent only under Env/Inv ({why}) but the sweep observed {constrained} of {} ({} killed of {}){}",
                all.total,
                all.killed,
                all.total,
                if constrained == 0 { ": a stale justification" } else { "" }
            )))
        }
        Some((stated, why)) => lines.push(format!(
            "  {stated} mutant(s) equivalent only under Env/Inv, justified by the brick: {}",
            why.trim()
        )),
    }
    if must_enumerate && !report.work.fully_enumerated() {
        found.push(Reason::SweepNotEnumerated(format!(
            "{params} ({role}): {} of {} comb/step (claim, mutant) pairs were enumerated as well as solved, over {} of {} mutants run (reset, invariant and bmc pairs are never enumerated and are not counted); a twin, or the one real set of a brick with no size parameter, carries the enumerated sweep",
            report.work.enumerated,
            report.work.miter_pairs,
            report.work.mutants_run,
            report.work.mutants
        )));
    }
    (found, lines)
}

/// What the engine said about one claim run on a deliberately wrong model.
enum Verdict {
    /// `Ok`: the engine accepted the wrong model.
    Accepted,
    /// A counterexample: the wrong model was rejected, with a witness.
    Rejected,
    /// The claim was not about the netlist `build` returns for its parameter set (or about no
    /// registered parameter set at all).
    WrongNet(String),
    /// Anything else (a budget, a build error, a refusal): no verdict about the model.
    Other(String),
}

/// Row 5, the model sabotages.  A sabotage counts as **rejected** only when the engine returns its
/// counterexample for **every** registered parameter set, run on the **unmutated netlist**: the
/// digest of the netlist each job carries is computed here and must be the one of `build`, and
/// each claim id must be that of a registered parameter set.  Any other error (the brick's
/// `prove` answering "not implemented", an unknown sabotage name, a budget, a build error) is
/// `sabotage-not-run`: it says nothing about whether the model has teeth.
fn row5_sabotage(b: &dyn BrickProof) -> Vec<Reason> {
    let names = b.sabotages();
    if names.is_empty() {
        return vec![Reason::ControlMissing(
            "the brick lists no model sabotage".to_string(),
        )];
    }
    let sets = b.sets();
    // per set: the claim id prefix and the digest of the module `build` returns
    let want: Vec<(String, Option<String>)> = sets
        .iter()
        .map(|s| {
            (
                kit::claim_id(b, &s.params).unwrap_or_default(),
                built_digest(b, &s.params),
            )
        })
        .collect();
    let mut found = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let mut verdicts: Vec<(Option<usize>, Verdict)> = Vec::new();
        let mut called = false;
        let result = b.prove(Some(i), &mut |jobs: &[hw_proof::Job<'_>]| {
            called = true;
            for job in jobs {
                let id = job.claim.id();
                let set = want.iter().position(|(p, _)| {
                    !p.is_empty()
                        && (id == p
                            || id
                                .strip_prefix(p.as_str())
                                .is_some_and(|r| r.starts_with('/')))
                });
                let verdict = match set {
                    None => Verdict::WrongNet(format!(
                        "claim {id} is not about any registered parameter set"
                    )),
                    Some(k) if want[k].1.is_none() => {
                        Verdict::Other("the parameter set does not build".to_string())
                    }
                    Some(k) if kit::module_digest(job.net).ok() != want[k].1 => {
                        Verdict::WrongNet(format!(
                            "claim {id} ran on a netlist that is not build({})",
                            sets[k].params
                        ))
                    }
                    Some(_) => match hw_proof::prove(&job.claim, job.net, &kit::limits()) {
                        Ok(_) => Verdict::Accepted,
                        Err(hw_proof::Failure::Counterexample(_)) => Verdict::Rejected,
                        Err(other) => Verdict::Other(other.to_string()),
                    },
                };
                verdicts.push((set, verdict));
            }
            Err(kit::refusal("sabotage probe finished"))
        });
        if !called {
            let why = match result {
                Err(f) => f.to_string(),
                Ok(_) => "prove returned without running the engine".to_string(),
            };
            found.push(Reason::SabotageNotRun(format!(
                "sabotage `{name}` never reached the engine: {why}"
            )));
            continue;
        }
        // every registered parameter set must have been run
        let covered: BTreeSet<usize> = verdicts.iter().filter_map(|(k, _)| *k).collect();
        if covered.len() != sets.len() {
            found.push(Reason::SabotageNotRun(format!(
                "sabotage `{name}` ran claims for {} of {} registered parameter sets",
                covered.len(),
                sets.len()
            )));
        }
        for (k, v) in &verdicts {
            let params = k.map_or("?", |k| sets[k].params.as_str());
            match v {
                Verdict::Rejected => {}
                Verdict::Accepted => found.push(Reason::SabotageAccepted(format!(
                    "the engine accepted the wrong model `{name}` for {params}"
                ))),
                Verdict::WrongNet(why) => {
                    found.push(Reason::NetlistNotBuilt(format!("sabotage `{name}`: {why}")))
                }
                Verdict::Other(why) => found.push(Reason::SabotageNotRun(format!(
                    "sabotage `{name}` for {params} gave no counterexample: {why}"
                ))),
            }
        }
    }
    found
}

/// Row 6 (public so a test can hand it claims whose rows were altered): a real instance, a twin,
/// and every twin enumerated over its full domain.
pub fn check_roles(b: &dyn BrickProof, claims: &[VerifiedClaim]) -> Vec<Reason> {
    let sets = b.sets();
    let mut found = Vec::new();
    if b.no_size_parameter() {
        // A block with no size has nothing to shrink, so the "enumerable twin" has no meaning
        // and a renamed copy would be a second claim about the same circuit.  Instead: exactly
        // one parameter set, the real one, and it must itself be enumerated over the full
        // domain (a block with no size parameter is small by construction; if its inputs did
        // not fit the bound, it would not be a candidate for this declaration).
        match sets.as_slice() {
            [] => found.push(Reason::NoRealInstance),
            [s] => {
                if s.role != Role::Real {
                    found.push(Reason::NoRealInstance);
                }
                let full = claims
                    .iter()
                    .filter(|c| c.line.params == s.params)
                    .flat_map(|c| c.rows.iter().filter(|r| c.line.requires.contains(&r.id)))
                    .any(|r| {
                        r.method == "enumerated" && word_after(&r.text, "domain") == Some("full")
                    });
                if !full {
                    found.push(Reason::ExhaustiveNotFull(format!(
                        "{} declares no size parameter, so its one real set must itself be enumerated over the full domain, and no row says `method enumerated` with `domain full`",
                        s.params
                    )));
                }
            }
            many => found.push(Reason::ParamlessShape(format!(
                "the brick declares no size parameter but registers {} parameter sets; it registers exactly one, the real instance",
                many.len()
            ))),
        }
        return found;
    }
    if !sets.iter().any(|s| s.role == Role::Real) {
        found.push(Reason::NoRealInstance);
    }
    if !sets.iter().any(|s| s.role == Role::Twin) {
        found.push(Reason::NoTwin);
    }
    // Wherever the minimum demands `exhaustive` (a twin always; a real instance whose inputs fit
    // the enumeration bound), the row must be enumerated over the *full* domain: a claim with an
    // environment or don't-care bits written into the brick would restrict it and still be
    // called exhaustive.
    for s in sets.iter().filter(|s| s.role != Role::Twin) {
        if !minimum_obligations(b, s).iter().any(|o| o == "exhaustive") {
            continue;
        }
        let of_set = || claims.iter().filter(|c| c.line.params == s.params);
        // a missing `exhaustive` row is `obligation-missing` (row 4), not said twice
        if !of_set().any(|c| c.line.requires.iter().any(|r| r.ends_with("/exhaustive"))) {
            continue;
        }
        let full = of_set()
            .flat_map(|c| c.rows.iter().filter(|r| c.line.requires.contains(&r.id)))
            .any(|r| r.method == "enumerated" && word_after(&r.text, "domain") == Some("full"));
        if !full {
            found.push(Reason::ExhaustiveNotFull(format!(
                "{} must be enumerated over the full domain (its inputs fit the bound) and no row says `method enumerated` with `domain full`",
                s.params
            )));
        }
    }
    for s in sets.iter().filter(|s| s.role == Role::Twin) {
        // A row the claim requires whose own fields say it was enumerated over the full domain:
        // the engine's words (`method enumerated`, `domain full`), not a suffix of an id.
        let enumerated = claims
            .iter()
            .filter(|c| c.line.params == s.params)
            .flat_map(|c| c.rows.iter().filter(|r| c.line.requires.contains(&r.id)))
            .any(|r| r.method == "enumerated" && word_after(&r.text, "domain") == Some("full"));
        if !enumerated {
            found.push(Reason::TwinNotEnumerated(format!(
                "the twin {} has no row enumerated over the full domain",
                s.params
            )));
        }
    }
    found
}

/// Row 6b, the time-dependent pattern (ING05 2.10), for a brick that has one (public for tests).
///
/// The pattern has three parts and the report shows the **weakest**:
///
/// 1. *the netlist equals the spec machine from every state*: read here from the receipt's own
///    rows, never from the brick's word: every `twin` needs a row enumerated over the full domain
///    (`exhaustive`), every `real` set a functional step row checked by SAT with a DRAT certificate
///    (`checked`); a `/miter` row counts only if it says `collapsed no`;
/// 2. and 3. are **run** by the brick's [`BrickProof::pattern`] and are not receipt rows.
///
/// A brick with no pattern (`pattern()` is empty) has no such row.  Returns the failures and the
/// report lines.
pub fn row6b_pattern(b: &dyn BrickProof, claims: &[VerifiedClaim]) -> (Vec<Reason>, Vec<String>) {
    let declared = b.time_dependent();
    let parts = match b.pattern() {
        Ok(p) if p.is_empty() && !declared => return (Vec::new(), Vec::new()),
        Ok(p) if p.is_empty() => {
            return (
                vec![Reason::PatternFailed(
                    "the brick is declared time-dependent but its pattern has no parts".to_string(),
                )],
                Vec::new(),
            )
        }
        Ok(_) if !declared => {
            return (
                vec![Reason::PatternFailed(
                    "the brick reports a pattern but is not declared time-dependent".to_string(),
                )],
                Vec::new(),
            )
        }
        Ok(p) => p,
        Err(e) => return (vec![Reason::PatternFailed(e)], Vec::new()),
    };
    let mut found = Vec::new();
    let mut lines = Vec::new();
    // Part 1, from the rows.
    let mut part1 = Rung::Checked;
    let (mut real, mut twin) = (0, 0);
    // Whether every set has the row that earns the words "from every state": a SAT row with a
    // DRAT certificate and neither an invariant nor an environment (real), or a row enumerated
    // over the full domain (twin).  Otherwise the evidence is "under the invariant".
    let mut every_state = true;
    for s in b.sets() {
        let rows: Vec<_> = claims
            .iter()
            .filter(|c| c.line.params == s.params)
            .flat_map(|c| c.rows.iter().filter(|r| c.line.requires.contains(&r.id)))
            .collect();
        // A row the encoder folded to a constant (VER18 6.6) is `trivial-miter`: it is no SAT
        // evidence, whatever its method or id says.  Only `collapsed no` counts.
        let independent = |text: &str| word_after(text, "collapsed") == Some("no");
        let sat = rows.iter().any(|r| {
            r.method == "sat-drat"
                && independent(&r.text)
                && (word_after(&r.text, "kind") == Some("step-equiv") || r.id.ends_with("/miter"))
        });
        let sat_all = rows.iter().any(|r| {
            r.method == "sat-drat"
                && independent(&r.text)
                && word_after(&r.text, "kind") == Some("block")
                && word_after(&r.text, "inv") == Some("-")
                && word_after(&r.text, "env") == Some("-")
        });
        let enumerated = rows
            .iter()
            .any(|r| r.method == "enumerated" && word_after(&r.text, "domain") == Some("full"));
        match s.role {
            Role::Real => {
                real += 1;
                if !sat {
                    found.push(Reason::PatternFailed(format!(
                        "part 1: the real set {} has no functional step row checked by SAT with a DRAT certificate",
                        s.params
                    )));
                }
                every_state &= sat_all;
            }
            Role::Twin => {
                twin += 1;
                if !enumerated {
                    found.push(Reason::PatternFailed(format!(
                        "part 1: the twin {} has no row enumerated over every state and input",
                        s.params
                    )));
                }
                every_state &= enumerated;
                part1 = part1.min(Rung::Exhaustive);
            }
        }
    }
    let scope = if every_state {
        "from every state"
    } else {
        "under the invariant"
    };
    lines.push(format!(
        "pattern part 1 [checked for the {real} real set(s), exhaustive for the {twin} twin(s)]: the netlist equals the spec machine {scope} (receipt rows)"
    ));
    let mut weakest = part1;
    let mut seen = vec![1u8];
    for part in &parts {
        // Part 1 is read from the rows; only parts 2 and 3 are the brick's word, each once, and
        // each at no more than the rung its method can earn: a run of a machine over a finite
        // grid is `exhaustive` at best, a simulation from reset is `tested`.
        let cap = match part.part {
            2 => Some(Rung::Exhaustive),
            3 => Some(Rung::Tested),
            _ => None,
        };
        match cap {
            None => found.push(Reason::PatternFailed(format!(
                "part {} is not part 2 or 3",
                part.part
            ))),
            Some(cap) if part.rung > cap => found.push(Reason::PatternFailed(format!(
                "part {} claims {} but its method earns at most {}",
                part.part,
                part.rung.word(),
                cap.word()
            ))),
            Some(_) => {}
        }
        if seen.contains(&part.part) {
            found.push(Reason::PatternFailed(format!(
                "part {} is reported twice",
                part.part
            )));
        }
        seen.push(part.part);
        weakest = weakest.min(part.rung);
        lines.push(format!(
            "pattern part {} [{}]: {} (by {})",
            part.part,
            part.rung.word(),
            part.what,
            part.how
        ));
    }
    if !(seen.contains(&2) && seen.contains(&3)) {
        found.push(Reason::PatternFailed(
            "the pattern needs parts 2 and 3".to_string(),
        ));
    }
    lines.push(format!(
        "pattern weakest rung: {} (no part is labelled bounded)",
        weakest.word()
    ));
    (found, lines)
}

/// Row 7, the receipt.
fn row7_receipt(b: &dyn BrickProof, ctx: &Ctx, generated: &str) -> Vec<Reason> {
    let path = ctx.receipt_path(b.name());
    if !io::exists(&path) {
        return vec![Reason::ReceiptMissing(format!(
            "{} does not exist",
            io::show(&path)
        ))];
    }
    match io::read_text(&path) {
        Err(e) => vec![Reason::ReceiptMissing(e)],
        Ok(committed) => match hw_proof::compare(&committed, generated) {
            Ok(()) => Vec::new(),
            Err(f) => vec![Reason::ReceiptStale(f.to_string())],
        },
    }
}

/// Row 7, the versions table: this brick's rows must pin its modules, and no row may belong to a
/// brick that is not registered (`lock-stale`: a deleted brick's pin would otherwise live on).
fn row7_lock(
    b: &dyn BrickProof,
    all: &[&dyn BrickProof],
    ctx: &Ctx,
    registry: &Registry,
) -> Vec<Reason> {
    let mut found = Vec::new();
    let digests = match kit::module_digests(b) {
        Ok(d) => d,
        Err(e) => return vec![Reason::LockNotPinned(e)],
    };
    let current = match registry
        .version_rows(&|m| digests.iter().find(|(n, _)| n == m).map(|(_, d)| d.clone()))
    {
        Ok(rows) => rows,
        Err(e) => return vec![Reason::LockNotPinned(e.to_string())],
    };
    let bytes = match io::read_file(&ctx.versions_path()) {
        Ok(t) => t,
        Err(e) => return vec![Reason::LockNotPinned(e)],
    };
    let table = match parse_versions(&bytes) {
        Ok(t) => t,
        Err(e) => return vec![Reason::LockNotPinned(e.to_string())],
    };
    let mine: Vec<_> = table
        .iter()
        .filter(|r| r.name == b.name())
        .cloned()
        .collect();
    for r in &table {
        if !all.iter().any(|x| x.name() == r.name) {
            found.push(Reason::LockStale(format!(
                "the table pins {} v{} and no registered brick has that name",
                r.name, r.version
            )));
        }
    }
    if let Err(e) = check_versions(&mine, &current) {
        found.push(Reason::LockNotPinned(e.to_string()));
    }
    if let Some(base) = &ctx.versions_base {
        match parse_versions(base.as_bytes()) {
            Ok(base_rows) => {
                if let Err(e) = check_transition(&base_rows, &table) {
                    found.push(Reason::LockTransition(e.to_string()));
                }
            }
            Err(e) => found.push(Reason::LockTransition(format!("the base table: {e}"))),
        }
    }
    found
}

/// The precondition of every `conform`: both generated indexes agree with their directories.
pub fn check_indexes(ctx: &Ctx) -> Vec<Reason> {
    let mut found = Vec::new();
    let sites = [
        (Kind::Bricks, ctx.program_dir.join("src").join("bricks")),
        (
            Kind::Models,
            ctx.packages_root
                .join("brick-models")
                .join("src")
                .join("models"),
        ),
    ];
    for (kind, dir) in sites {
        let result = io::list_files(&dir).and_then(|files| {
            index::modules_of(&files)
                .map_err(|e| e.to_string())
                .and_then(|dirset| {
                    io::read_text(&dir.join("mod.rs"))
                        .and_then(|t| index::check(kind, &t, &dirset).map_err(|e| e.to_string()))
                })
        });
        if let Err(e) = result {
            found.push(Reason::IndexStale(format!("{}: {e}", io::show(&dir))));
        }
    }
    found
}
