//! # `conform`: is this brick *validated*? (ING05 section 2.14)
//!
//! A brick is tagged **validated** only if a machine can answer "yes" to every row of a checklist
//! without a human reading anything.  Think of a pilot's pre-flight checklist: each line is a
//! yes/no question, and a "no" says *which* line, so the fix is obvious.  This module is that
//! checklist.  Every failure is a [`Reason`] with a **name** (`model-imports-builder`,
//! `control-missing`, ...) and a detail, and a test asserts the name, never only "it failed".
//!
//! ```text
//!   row 1  builder, registration, injective module names, typed errors   registration, module-name, params-accepted
//!   row 2  independence: no builder in the model, no manifest edge,      model-imports-builder, manifest-edge,
//!          the file list is the import set, the spec digest                model-files, spec-digest
//!   row 3  contracts/<name>.md and its provenance                        contract-missing, contract-incomplete,
//!                                                                         contract-not-pending
//!   row 4  prove() produces the declared obligations, matching the       prove-failed, obligation-missing,
//!          registration                                                   registry-mismatch
//!   row 5  an engine control per row; the model sabotages are rejected   control-missing, sabotage-accepted
//!   row 6  a real instance and an enumerable twin                        no-real-instance, no-twin, twin-not-enumerated
//!   row 7  the committed receipt is current; the versions table pins it  receipt-missing, receipt-stale,
//!                                                                         lock-not-pinned, lock-transition
//!   row 8  Verilog votes (K5)                                            pending, never a pass
//!   row 9  README gates, changelog shard, coverage (repository gates)    pending, never a pass
//! ```
//!
//! Rows 1 to 7 are run for every brick, **all of them, even after a failure** (so one report lists
//! every problem), except where a row needs what an earlier failure took away (no receipt can be
//! compared if `prove` failed).  The sweep and the named design sabotage that ING05 2.14 puts in
//! row 5 are slice K4's and are reported `pending`.
//!
//! ## What `conform` does not do
//!
//! It checks that evidence *exists, is current and is shaped as promised*.  It does not make the
//! evidence stronger than the engine's own labels: a row is `checked` or `exhaustive`, and this
//! program never says more.

use crate::independence;
use crate::index::{self, Kind};
use crate::io;
use crate::kit::{self, BrickProof, Role};
use brick_kit::{check_transition, check_versions, parse_versions, Registry};
use coding_adventures_sha256::sha256_hex;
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
    /// Row 6: no parameter set has the role `real`.
    NoRealInstance,
    /// Row 6: no parameter set has the role `twin`.
    NoTwin,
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
    /// Precondition: a generated index and its directory disagree.
    IndexStale(String),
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
            Reason::ContractMissing(_) => "contract-missing",
            Reason::ContractIncomplete(_) => "contract-incomplete",
            Reason::ContractNotPending => "contract-not-pending",
            Reason::ProveFailed(_) => "prove-failed",
            Reason::ObligationMissing(_) => "obligation-missing",
            Reason::RegistryMismatch(_) => "registry-mismatch",
            Reason::ControlMissing(_) => "control-missing",
            Reason::SabotageAccepted(_) => "sabotage-accepted",
            Reason::NoRealInstance => "no-real-instance",
            Reason::NoTwin => "no-twin",
            Reason::TwinNotEnumerated(_) => "twin-not-enumerated",
            Reason::ReceiptMissing(_) => "receipt-missing",
            Reason::ReceiptStale(_) => "receipt-stale",
            Reason::LockNotPinned(_) => "lock-not-pinned",
            Reason::LockTransition(_) => "lock-transition",
            Reason::IndexStale(_) => "index-stale",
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
            | Reason::ContractMissing(d)
            | Reason::ContractIncomplete(d)
            | Reason::ProveFailed(d)
            | Reason::ObligationMissing(d)
            | Reason::RegistryMismatch(d)
            | Reason::ControlMissing(d)
            | Reason::SabotageAccepted(d)
            | Reason::TwinNotEnumerated(d)
            | Reason::ReceiptMissing(d)
            | Reason::ReceiptStale(d)
            | Reason::LockNotPinned(d)
            | Reason::LockTransition(d)
            | Reason::IndexStale(d) => d,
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

/// Run the checklist on one brick.  See the module documentation for the rows.
pub fn conform(b: &dyn BrickProof, ctx: &Ctx) -> Report {
    let mut r = Report {
        brick: b.name().to_string(),
        ..Report::default()
    };
    let (found, registry) = row1(b);
    r.row("1 builder, registration, module names, typed errors", found);
    r.row("2a independence of the model", row2_independence(b, ctx));
    r.row("3 contract and provenance", row3(b, ctx));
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
            r.row("6 a real instance and an enumerable twin", row6(b, &claims));
            r.row(
                "7a the committed receipt is current",
                row7_receipt(b, ctx, text),
            );
        }
        (Err(f), _) => r.failures.push(Reason::ProveFailed(f.to_string())),
        (Ok(_), None) => {} // the registration failure is already reported
    }
    r.row("5b every model sabotage is rejected", row5_sabotage(b));
    if let Some(registry) = &registry {
        r.row(
            "7b brick-versions.lock pins the modules",
            row7_lock(b, ctx, registry),
        );
    }
    r.pending
        .push("5c the single-cell sweep and the named design sabotage (K4)");
    r.pending.push("8 the Verilog votes (K5)");
    r.pending
        .push("9 README quality gates, changelog shard, coverage (repository gates)");
    r
}

/// Row 1.
fn row1(b: &dyn BrickProof) -> (Vec<Reason>, Option<Registry>) {
    let mut found = Vec::new();
    let registry = match kit::registry(&[b]) {
        Ok(g) => Some(g),
        Err(e) => {
            found.push(Reason::Registration(e.to_string()));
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

/// The builder crates whose manifests are scanned for an edge to `brick-models`.
const BUILDER_CRATES: [&str; 5] = [
    "hnl-builder",
    "hnl-bricks-comb",
    "hnl-bricks-mem",
    "hnl-bricks-io",
    "hnl-bricks-bus",
];

/// Row 2, the independence half: the source scan, the manifest edges and the file list.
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

/// The forbidden manifest edges under `ctx.packages_root`.  `brick-models`'s own manifest must
/// exist; a builder crate that is not there yet (a later family) is skipped.
pub fn manifest_edges(ctx: &Ctx) -> Result<Vec<independence::Edge>, String> {
    let models = io::read_text(&ctx.packages_root.join("brick-models").join("Cargo.toml"))?;
    let mut builders = Vec::new();
    for name in BUILDER_CRATES {
        let p = ctx.packages_root.join(name).join("Cargo.toml");
        if io::exists(&p) {
            builders.push((name.to_string(), io::read_text(&p)?));
        }
    }
    independence::check_edges(&models, &builders)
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
    let headings: BTreeSet<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("## "))
        .map(str::trim)
        .collect();
    for s in CONTRACT_SECTIONS {
        if !headings.contains(s) {
            found.push(Reason::ContractIncomplete(format!("no `## {s}` section")));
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
    for s in b.sets() {
        let Ok(prefix) = kit::claim_id(b, &s.params) else {
            continue;
        };
        let listed: BTreeSet<&str> = claims
            .iter()
            .filter(|c| c.line.params == s.params)
            .flat_map(|c| c.line.requires.iter().map(String::as_str))
            .collect();
        for o in &s.obligations {
            let id = format!("{prefix}/{o}");
            if !listed.contains(id.as_str()) {
                found.push(Reason::ObligationMissing(id));
            }
        }
    }
    (found, claims)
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
    let want = match brick::spec_source_of_files(&list) {
        Ok(s) => sha256_hex(&s),
        Err(e) => return vec![Reason::SpecDigest(e.to_string())],
    };
    let mut found = Vec::new();
    for line in text.lines().filter(|l| l.starts_with("claim ")) {
        if word_after(line, "spec") != Some(want.as_str()) {
            let id = line.split(' ').nth(1).unwrap_or("?");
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

/// Row 5, the model sabotages.
fn row5_sabotage(b: &dyn BrickProof) -> Vec<Reason> {
    let names = b.sabotages();
    if names.is_empty() {
        return vec![Reason::ControlMissing(
            "the brick lists no model sabotage".to_string(),
        )];
    }
    let mut found = Vec::new();
    for (i, name) in names.iter().enumerate() {
        if kit::receipt(b, Some(i)).is_ok() {
            found.push(Reason::SabotageAccepted(format!(
                "the engine accepted the wrong model `{name}`"
            )));
        }
    }
    found
}

/// Row 6.
fn row6(b: &dyn BrickProof, claims: &[VerifiedClaim]) -> Vec<Reason> {
    let sets = b.sets();
    let mut found = Vec::new();
    if !sets.iter().any(|s| s.role == Role::Real) {
        found.push(Reason::NoRealInstance);
    }
    if !sets.iter().any(|s| s.role == Role::Twin) {
        found.push(Reason::NoTwin);
    }
    for s in sets.iter().filter(|s| s.role == Role::Twin) {
        let enumerated = claims
            .iter()
            .filter(|c| c.line.params == s.params)
            .any(|c| c.line.requires.iter().any(|id| id.ends_with("/exhaustive")));
        if !enumerated {
            found.push(Reason::TwinNotEnumerated(format!(
                "the twin {} has no exhaustive row",
                s.params
            )));
        }
    }
    found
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

/// Row 7, the versions table: this brick's rows only (the table holds every brick's).
fn row7_lock(b: &dyn BrickProof, ctx: &Ctx, registry: &Registry) -> Vec<Reason> {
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
