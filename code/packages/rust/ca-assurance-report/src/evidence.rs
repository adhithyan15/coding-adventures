//! # Evidence manifests and report derivation (VER04h section 9)
//!
//! An assurance report may only quote numbers that a run wrote down.  This
//! module reads the manifests those runs produced
//!
//! * `evidence/test-manifest.json`  (generated Warrant test target),
//! * `evidence/proof-manifest.json` (Warrant-driven proof obligations),
//! * `evidence/bench-manifest.json` (microbenchmark target),
//!
//! plus the effect certificate and the Warrant document itself, and does two
//! things with them:
//!
//! 1. **derive** every claim number, label and certificate digest
//!    ([`derive_claims`]) and every `PackageAuditContext` flag
//!    ([`Evidence::audit_context`]) -- the generator contains no literal
//!    evidence;
//! 2. **cross-check** an existing report against them ([`verify_evidence`]),
//!    failing closed on unknown evidence ids, count/label drift, certificate
//!    files that do not match their hashes, Warrant claims without evidence,
//!    stale manifests, and a "no unsafe" claim next to a declared unsafe
//!    exception.
//!
//! Since VER13 (AS-001a part 2) [`Evidence::load`] also loads the assumption
//! catalogue found above the package directory ([`crate::catalogue`]), claims
//! cite catalogue ids, and [`verify_evidence`] runs the assumption rules
//! AC-1..AC-14 of [`crate::assumptions`] before comparing claims field by field.
//!
//! ## Hardening (security review B1-B9)
//!
//! Everything read from disk is untrusted until proven otherwise: manifests and
//! certificates are size-capped ([`MAX_MANIFEST_BYTES`], [`MAX_CERTIFICATE_BYTES`]),
//! JSON objects with duplicate keys are rejected by the parser, ids may not
//! repeat (within or across manifests) or collide with attestation ids, the
//! Warrant path must be the package's own spec and may not escape the
//! repository, the effect certificate must be well typed and is cross-checked
//! against a scan of `src/**/*.rs` for `unsafe`, and every claim is matched to
//! the derived one by exact id with no duplicates or extras.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::{
    is_package_spec_path, parse_evidence_bindings, EvidenceBindingFile,
};
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::codegen::{
    classify_claims, find_operation_in_expr, ClaimKind,
};
use coding_adventures_warrant_grammar::evidence::state_roles::{
    derive_checked_state_roles, CheckedStateRole, CheckedStateRolePlan, EvidenceSourceContext,
};
use coding_adventures_warrant_grammar::evidence::{
    plan_evidence_registrations, EvidenceOptions, EvidenceRegistrationPlan, RegistrationCredit,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_document, Declaration, ParserLimits, WarrantFile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};
use coding_adventures_warrant_ir::source_frame::parse_warrant_source_frame;

use crate::assumptions::{
    check_assumptions, derive_claim_assumptions, op_claim_kinds, remaining_by_layer,
    AssumptionCheckError, BASELINE_RUNG, HOST_STACK,
};
use crate::catalogue::CatalogueSet;
use crate::json::JsonValue;
use crate::matrix::{AuditEvidence, LanguageSafetyProfile, PackageAuditContext, WeaknessStatus};
use crate::profile::AuditProfile;
use crate::report::{
    AssuranceReport, ClaimEvidence, ExhaustiveEvidence, FuzzEvidence, OperationObservation,
    ProofEvidence, PropertyEvidence, RungsSummary, StateRoleObservation,
};

/// Why evidence could not be loaded or derived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceError(pub String);

impl fmt::Display for EvidenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "evidence error: {}", self.0)
    }
}

impl std::error::Error for EvidenceError {}

fn err<T>(msg: impl Into<String>) -> Result<T, EvidenceError> {
    Err(EvidenceError(msg.into()))
}

// ---------------------------------------------------------------------------
// Manifest models
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct TestEntry {
    pub id: String,
    pub kind: String,
    pub op: String,
    pub claim: String,
    pub verdict: String,
    pub cases: u64,
    pub discarded: u64,
    pub unreachable_by_type: u64,
    pub iterations: u64,
    pub admitted: u64,
    pub equal_cases: u64,
    pub caught_by: String,
    /// WX-H: the peak live heap the allocation observer measured over every
    /// instance of this entry (absent when the entry was not observed).
    pub max_observed_heap: Option<u64>,
    /// WX-H: the `heap` bound evaluated at the instance that peaked.
    pub bound_at_max: Option<u64>,
    /// Present only in the source-derived mixed WX-H/WX-G profile. `Some([])`
    /// is distinct from a missing field and means no monitored op was callable.
    pub operation_observations: Option<Vec<OperationObservation>>,
}

#[derive(Clone, Debug, Default)]
struct ParsedTestEntries {
    tests: Vec<TestEntry>,
    state_role_observations: BTreeMap<String, Option<Vec<StateRoleObservation>>>,
}

/// Parse test rows from one already parsed manifest. The full Evidence loader
/// and the bounded host-snapshot API share this path so absent observation
/// arrays and count-field rules cannot drift between their validators.
fn parse_test_entries(
    manifest: &JsonValue,
    seen: &mut BTreeSet<String>,
    pinned: &mut BTreeMap<String, BTreeMap<String, String>>,
) -> Result<ParsedTestEntries, EvidenceError> {
    let rows = manifest
        .get("tests")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| EvidenceError("test manifest has no tests".into()))?;
    let mut parsed_entries = ParsedTestEntries::default();
    for t in rows {
        let what = "test manifest";
        if t.get("operation_observations").is_some() || t.get("state_role_observations").is_some() {
            let raw_id = t
                .get("id")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| EvidenceError("test manifest: `id` must be a string".into()))?;
            if raw_id.len() > MAX_OBSERVATION_TEST_ID_BYTES {
                return err(format!(
                    "test manifest observation id exceeds the {MAX_OBSERVATION_TEST_ID_BYTES}-byte generated-id limit"
                ));
            }
        }
        let id = req_text(t, "id", what)?;
        claim_id(seen, &id, what)?;
        record_pinned(t, &id, pinned)?;
        let kind = req_text(t, "kind", what)?;
        let op = if kind == "lemma" {
            req_text(t, "op", what)?
        } else {
            text(t, "op")
        };
        let required_lemma_count = |field| {
            if kind == "lemma" {
                req_num(t, field, &format!("{what} lemma `{id}`"))
            } else {
                num(t, field)
            }
        };
        let cases = required_lemma_count("cases")?;
        let discarded = required_lemma_count("discarded")?;
        let admitted = required_lemma_count("admitted")?;
        let operation_observations = match t.get("operation_observations") {
            None => None,
            Some(value) => {
                let rows = value
                    .as_array()
                    .filter(|rows| rows.len() <= 4096)
                    .ok_or_else(|| EvidenceError(format!(
                        "test manifest `{id}` operation_observations must be an array of at most 4096 rows"
                    )))?;
                let mut parsed = Vec::with_capacity(rows.len());
                for row in rows {
                    let mut observation = crate::report::observation_from_json(row, false)
                        .map_err(|e| {
                            EvidenceError(format!(
                                "test manifest `{id}` operation observation: {e}"
                            ))
                        })?;
                    observation.test_id = id.clone();
                    parsed.push(observation);
                }
                Some(parsed)
            }
        };
        let state_role_observations = match t.get("state_role_observations") {
            None => None,
            Some(value) => {
                let rows = value
                    .as_array()
                    .filter(|rows| rows.len() <= 4096)
                    .ok_or_else(|| EvidenceError(format!(
                        "test manifest `{id}` state_role_observations must be an array of at most 4096 rows"
                    )))?;
                let mut parsed = Vec::with_capacity(rows.len());
                for row in rows {
                    let mut observation = crate::report::state_role_observation_from_json(
                        row, false,
                    )
                    .map_err(|e| {
                        EvidenceError(format!("test manifest `{id}` state role observation: {e}"))
                    })?;
                    observation.test_id = id.clone();
                    parsed.push(observation);
                }
                Some(parsed)
            }
        };
        parsed_entries
            .state_role_observations
            .insert(id.clone(), state_role_observations);
        parsed_entries.tests.push(TestEntry {
            id,
            kind,
            op,
            claim: text(t, "claim"),
            verdict: req_text(t, "verdict", what)?,
            cases,
            discarded,
            unreachable_by_type: num(t, "unreachable_by_type")?,
            iterations: num(t, "iterations")?,
            admitted,
            equal_cases: num(t, "equal_cases")?,
            caught_by: text(t, "caught_by"),
            max_observed_heap: opt_num(t, "max_observed_heap")?,
            bound_at_max: opt_num(t, "bound_at_max")?,
            operation_observations,
        });
    }
    Ok(parsed_entries)
}

#[derive(Clone, Debug)]
pub struct CertRef {
    pub id: String,
    pub kind: String,
}

/// `CertRef::kind` of a certificate whose miter collapsed to a constant before
/// any SAT work: valid, but vacuous evidence the report must label as such.
pub const TRIVIAL_CERT_KIND: &str = "trivial-miter-collapsed";
/// `certificate_kind` value of a claim backed by at least one trivial certificate.
pub const TRIVIAL_MARK: &str = "trivial-miter";
/// `certificate_kind` value of a claim backed only by non-trivial miters.
pub const MITER_MARK: &str = "miter";

/// Largest manifest / effect certificate / spec / source file we will read.
pub const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;
/// Largest DIMACS or DRAT certificate file we will read.
pub const MAX_CERTIFICATE_BYTES: u64 = 64 * 1024 * 1024;

/// Attestation that the Warrant document labels every operand of every
/// operation `public` (derived from the spec on disk by [`Evidence::load`];
/// see [`OpFacts::labelled_public`]).  It backs the "not applicable" CWE-208 row.
pub const NO_SECRET_OPERANDS_ATTESTATION: &str = "warrant-spec::all-operands-public";

/// The computed exemption that records CWE-208 as not applicable (no secret
/// operand, no constant-time obligation).  `--check` re-derives both facts.
pub const NOT_APPLICABLE_208_EXEMPTION: &str = "EXEMPT-CWE-208-NO-SECRET-OPERANDS";

/// Attestation ids derived from the effect certificate or the Warrant
/// document.  A manifest entry may not use one of these ids, or it could vouch
/// for them by itself.
pub const ATTESTATION_IDS: [&str; 16] = [
    "effect-certificate::proved",
    "analyzer::no-unsafe-or-ffi",
    "effect-certificate::unsafe-exception",
    "capability-audit::proc-empty",
    "capability-audit::fs-empty",
    "capability-audit::ui-empty",
    "capability-audit::stdout-empty",
    "capability-audit::rand-empty",
    "capability-audit::thread-empty",
    "capability-audit::no-external-resources",
    "capability-audit::no-database-sinks",
    "capability-audit::banned-constructs-clean",
    "capability-audit::no-secret-inputs",
    "analyzer::no-dynamic-eval",
    "analyzer::no-prototype-pollution",
    NO_SECRET_OPERANDS_ATTESTATION,
];

#[derive(Clone, Debug, Default)]
pub struct ProofEntry {
    pub id: String,
    pub op: String,
    pub function: String,
    pub kind: String,
    pub label: String,
    /// `pass`, `fail`, `unchecked` (resource not tracked) or `not-live` (the
    /// obligation was attempted and the tooling refused the source).
    pub verdict: String,
    pub max_len: u64,
    pub certificates: Vec<CertRef>,
    /// SHA-256 binding the entry to the lowered function and obligation
    /// (`warrant_proofs.rs`); empty when the manifest carries none.
    pub obligation_sha256: String,
    /// Free text the driver recorded (for `not-live`, the precise blocker).
    pub note: String,
}

impl ProofEntry {
    /// An obligation whose outcome is a verdict about the code, as opposed to
    /// a recorded inability to run it.
    fn is_live(&self) -> bool {
        self.verdict != "not-live" && self.verdict != "unchecked"
    }
}

/// The CWE-409 (decompression bomb) facts of a package, derived from the Warrant
/// document and the test manifest ([`Evidence::decompression_bounds`]).
///
/// A package that expands its input has an `output` bound row (WX-H) on the
/// operation that does it.  That row is a *generated property*: for every
/// admitted input, an `Ok` result is no larger than the bound, checked by an
/// exhaustive, a property and a fuzz suite named `<op>/output-bound`, every
/// instance of which also runs under the allocation observer against the op's
/// `heap` row.  This is what lets the report say something true about CWE-409.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DecompressionBounds {
    /// Operations with an `output` bound row, in document order.
    pub ops: Vec<String>,
    /// Ids of the passing `output-bound` suites that support the row (three
    /// per operation when complete).
    pub ids: Vec<String>,
    /// Why the evidence does not support a discharge; empty when it does.
    /// Each entry names an operation and the missing or failing fact.
    pub unproven: Vec<String>,
    /// Cases, iterations and the observed peak, for the row's reason text.
    pub cases: u64,
    pub max_observed_heap: u64,
    pub bound_at_max: u64,
}

/// The kinds of generated suite that carry an `output-bound` claim.
pub const OUTPUT_BOUND_SUITE_KINDS: [&str; 3] = ["exhaustive", "property", "fuzz"];

/// Facts read from the Warrant document that the manifests must cover.
#[derive(Clone, Debug, Default)]
pub struct SpecFacts {
    pub module: String,
    pub sha256: String,
    /// (claim name, operation) in document order.
    pub claims: Vec<(String, String)>,
    /// Complete source-derived applied-operation set for each subject claim.
    pub claim_operations: Vec<(String, Vec<String>)>,
    /// Model-only claims, separate from subject evidence and strength.
    pub model_lemmas: Vec<String>,
    pub examples: Vec<(String, String)>,
    /// Complete checked operation-call set for each example, in source order.
    pub example_operations: Vec<(String, Vec<String>)>,
    /// Complete checked operation-call set for each vectors table, in source order.
    pub table_operations: Vec<(String, Vec<String>)>,
    /// Operations in document order with their evidence obligations.
    pub ops: Vec<OpFacts>,
    /// Fully checked by-value roles, absent for roleless legacy packages.
    pub state_roles: Option<CheckedStateRolePlan>,
}

#[derive(Clone, Debug, Default)]
pub struct OpFacts {
    pub name: String,
    pub has_secret: bool,
    pub has_steps_bound: bool,
    /// The document declares an `output` bound row (WX-H) for this operation:
    /// the size of what the operation returns is bounded.  Only a decompressor
    /// (or another amplifier) has one.
    pub has_output_bound: bool,
    /// The document declares a `heap` bound row for this operation.
    pub has_heap_bound: bool,
    /// The document declares an `ensures` postcondition for this operation.
    pub has_postcondition: bool,
    pub postcondition_rows: usize,
    /// Every parameter of the operation has a `labels` row naming it (or one
    /// of its projections), and no row of the operation is `secret`.  An
    /// unlabelled parameter is *unclassified*, not public, so it leaves this
    /// `false`.
    pub labelled_public: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CertFacts {
    pub label: String,
    pub declared_effects: Vec<String>,
    /// Justifications of `banned_construct_exceptions` for `unsafe_code`.
    pub unsafe_exceptions: Vec<String>,
    pub other_exceptions: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Evidence {
    pub tests: Vec<TestEntry>,
    pub test_spec_sha256: String,
    pub test_source_sha256: String,
    pub bench_source_sha256: String,
    /// Files under `src/` whose code (not comments or strings) contains `unsafe`.
    pub unsafe_source_files: Vec<String>,
    pub proofs: Vec<ProofEntry>,
    pub proof_spec_sha256: String,
    pub proof_source_sha256: String,
    pub bench: Vec<(String, String)>,
    pub hw_instruction_counters: String,
    pub spec: SpecFacts,
    pub cert: CertFacts,
    pub source_sha256: String,
    /// Exact raw bindings digest asserted by a role-bearing test manifest.
    pub state_role_bindings_sha256: Option<String>,
    /// Presence-sensitive role observation arrays by registered positive id.
    /// `Some([])` remains distinguishable from a missing array.
    pub state_role_test_observations: BTreeMap<String, Option<Vec<StateRoleObservation>>>,
    /// The package's audit profile, read from `assurance-profile.json` with
    /// the digest of its exact bytes (`profile.sha256`), which a report binds
    /// as `profile_sha256`.  There is no default profile.
    pub profile: AuditProfile,
    pub proofs_dir: PathBuf,
    /// `rust/<package directory name>`: the package the evidence is about.
    pub package_id: String,
    /// The VER13 catalogue, evidence kinds and non-claims, with their digests.
    pub catalogue: CatalogueSet,
    /// The lane rungs of this package (VER04i 8.3), derived from the consumer
    /// registry and the lane loader.  Read by nothing that derives a Rust
    /// claim, rung or verdict.
    pub lanes: Vec<crate::lane_report::LaneRung>,
    /// SHA-256 (hex) of each manifest's bytes, by manifest name
    /// (`test`, `proof`, `bench`); AC-3 compares catalogue digests with it.
    pub manifest_sha256: BTreeMap<String, String>,
    /// Build tuples recorded by manifest entries that carry a `pinned`
    /// object, by evidence id (rule AC-9).  No manifest records one today.
    pub pinned: BTreeMap<String, BTreeMap<String, String>>,
}

/// Caller-trusted expectations for the exact files represented by one host
/// snapshot. These are comparison inputs, not signatures or proof of who ran
/// the tests.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostSnapshotExpectations<'a> {
    pub spec_sha256: Option<&'a str>,
    pub bindings_sha256: Option<&'a str>,
    pub source_frame_sha256: Option<&'a str>,
    pub test_manifest_sha256: Option<&'a str>,
}

/// Exact bounded bytes for the small host-evidence API. The package identity
/// and logical Warrant path are supplied by the trusted caller; no path is
/// selected by JSON. This API currently supports the lexical identity profile
/// `rust/<package-directory>` where replacing `-` with `_` yields the
/// `evidence.bindings` manifest package name. It does not resolve aliases from
/// Cargo metadata. Filesystem adapters must obtain these snapshots with the
/// repository's checked path readers before constructing this value.
#[derive(Clone, Copy, Debug)]
pub struct HostSnapshotInput<'a> {
    pub package_id: &'a str,
    pub expected_spec_path: &'a str,
    pub spec_bytes: &'a [u8],
    pub bindings_bytes: Option<&'a [u8]>,
    pub source_frame: &'a [u8],
    pub test_manifest: &'a [u8],
    pub expected: HostSnapshotExpectations<'a>,
}

/// One source-registered point from a validated host run. Fields are private
/// so consumers cannot turn a constructed row into a validated point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedHostPoint {
    id: String,
    kind: String,
    claim: String,
    op: String,
    verdict: String,
    calls: Vec<String>,
    credit: RegistrationCredit,
}

impl ValidatedHostPoint {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn kind(&self) -> &str {
        &self.kind
    }
    pub fn claim(&self) -> &str {
        &self.claim
    }
    pub fn op(&self) -> &str {
        &self.op
    }
    pub fn verdict(&self) -> &str {
        &self.verdict
    }
    pub fn calls(&self) -> &[String] {
        &self.calls
    }
    pub fn registration_credit(&self) -> RegistrationCredit {
        self.credit
    }
}

/// An opaque, internally consistent view of one exact host evidence
/// snapshot. Its digest identifies the supplied bytes; it does not attest that
/// a test process executed them.
#[derive(Clone, Debug)]
pub struct ValidatedHostRun {
    package_id: String,
    spec_path: String,
    spec_sha256: String,
    bindings_sha256: Option<String>,
    source_frame_sha256: String,
    test_manifest_sha256: String,
    fingerprint: String,
    points: Option<Vec<ValidatedHostPoint>>,
    operation_observations: Option<Vec<OperationObservation>>,
    state_role_observations: Option<Vec<StateRoleObservation>>,
    state_role_summaries: Option<Vec<crate::report::StateRoleSummary>>,
}

impl ValidatedHostRun {
    pub fn package_id(&self) -> &str {
        &self.package_id
    }
    pub fn spec_path(&self) -> &str {
        &self.spec_path
    }
    pub fn spec_sha256(&self) -> &str {
        &self.spec_sha256
    }
    pub fn bindings_sha256(&self) -> Option<&str> {
        self.bindings_sha256.as_deref()
    }
    pub fn source_frame_sha256(&self) -> &str {
        &self.source_frame_sha256
    }
    pub fn test_manifest_sha256(&self) -> &str {
        &self.test_manifest_sha256
    }
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
    /// `None` means no authoritative registration plan could be reconstructed
    /// (legacy bindings absent); it is not an empty passing roster.
    pub fn points(&self) -> Option<&[ValidatedHostPoint]> {
        self.points.as_deref()
    }
    /// `None` means the producer profile did not activate this telemetry.
    pub fn operation_observations(&self) -> Option<&[OperationObservation]> {
        self.operation_observations.as_deref()
    }
    /// `None` means no checked by-value roles were declared.
    pub fn state_role_observations(&self) -> Option<&[StateRoleObservation]> {
        self.state_role_observations.as_deref()
    }
    pub fn state_role_summaries(&self) -> Option<&[crate::report::StateRoleSummary]> {
        self.state_role_summaries.as_deref()
    }
}

/// Read `path` as bytes, refusing anything larger than `cap`.  The limit is
/// enforced on the bytes actually read (`take(cap + 1)`), not on a metadata
/// length that could change between the check and the read.
pub fn read_capped(path: &Path, cap: u64) -> Result<Vec<u8>, EvidenceError> {
    use std::io::Read as _;
    let file = std::fs::File::open(path)
        .map_err(|e| EvidenceError(format!("cannot read {}: {e}", path.display())))?;
    let mut bytes = Vec::new();
    file.take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| EvidenceError(format!("cannot read {}: {e}", path.display())))?;
    if bytes.len() as u64 > cap {
        return err(format!(
            "{} is larger than the {cap}-byte limit",
            path.display()
        ));
    }
    Ok(bytes)
}

fn parse(path: &Path) -> Result<JsonValue, EvidenceError> {
    Ok(parse_with_digest(path)?.0)
}

/// Parse a manifest and return the SHA-256 of the exact bytes parsed, so a
/// digest always describes what was read (no second read can differ).
fn parse_with_digest(path: &Path) -> Result<(JsonValue, String), EvidenceError> {
    let bytes = read_capped(path, MAX_MANIFEST_BYTES)?;
    parse_json_snapshot(&path.display().to_string(), &bytes)
}

/// Parse an exact in-memory JSON snapshot and hash the same bytes. The host
/// validator uses this path so parsed content and its fingerprint cannot come
/// from separate reads.
fn parse_json_snapshot(label: &str, bytes: &[u8]) -> Result<(JsonValue, String), EvidenceError> {
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return err(format!(
            "{label} is larger than the {MAX_MANIFEST_BYTES}-byte limit"
        ));
    }
    let digest = sha256_hex(bytes);
    let text =
        std::str::from_utf8(bytes).map_err(|_| EvidenceError(format!("{label} is not UTF-8")))?;
    let v = JsonValue::parse(text)
        .map_err(|e| EvidenceError(format!("{label} is not valid JSON: {e}")))?;
    Ok((v, digest))
}

/// The optional `pinned` build tuple of a manifest entry (rule AC-9): all four
/// fields of [`crate::catalogue::PINNED_FIELDS`], non-empty strings.
fn record_pinned(
    entry: &JsonValue,
    id: &str,
    out: &mut BTreeMap<String, BTreeMap<String, String>>,
) -> Result<(), EvidenceError> {
    if let Some(p) = entry.get("pinned") {
        let tuple =
            crate::catalogue::parse_pinned_object(p, id, false).map_err(|e| EvidenceError(e.0))?;
        out.insert(id.to_string(), tuple);
    }
    Ok(())
}

/// A required string field; wrong type or absence is an error, not `""`.
fn req_text(v: &JsonValue, key: &str, what: &str) -> Result<String, EvidenceError> {
    match v.get(key) {
        Some(JsonValue::String(s)) => Ok(s.clone()),
        Some(_) => err(format!("{what}: `{key}` must be a string")),
        None => err(format!("{what}: missing `{key}`")),
    }
}

fn opt_sha256(v: &JsonValue, key: &str, what: &str) -> Result<Option<String>, EvidenceError> {
    match v.get(key) {
        None => Ok(None),
        Some(JsonValue::String(value))
            if value.len() == 64
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) =>
        {
            Ok(Some(value.clone()))
        }
        Some(_) => err(format!(
            "{what}: `{key}` must be 64 lowercase hexadecimal digits"
        )),
    }
}

fn text(v: &JsonValue, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

/// Largest count a manifest may state: 2^53, the biggest integer a JSON
/// number (an `f64`) carries exactly.
pub const MAX_COUNT: u64 = 1 << 53;

/// Longest B1 test id emitted by the generated Warrant suite names: the
/// fixed `warrant/<module>/exhaustive/<claim>/output-bound` form, with both
/// identifiers at the Warrant v1 128-byte limit. Validate it before copying
/// the id into each observation row.
pub(crate) const MAX_OBSERVATION_TEST_ID_BYTES: usize = "warrant/".len()
    + coding_adventures_warrant_grammar::checker::MAX_IDENTIFIER_BYTES
    + "/exhaustive/".len()
    + coding_adventures_warrant_grammar::checker::MAX_IDENTIFIER_BYTES
    + "/output-bound".len();

/// A count field: absent is 0, but a present value must be a non-negative
/// integer no larger than [`MAX_COUNT`].  Negative, fractional, non-numeric
/// or oversized values fail closed (audit N3) instead of being clamped.
fn num(v: &JsonValue, key: &str) -> Result<u64, EvidenceError> {
    match v.get(key) {
        None => Ok(0),
        Some(x) => match x.as_i64().and_then(|n| u64::try_from(n).ok()) {
            Some(n) if n <= MAX_COUNT => Ok(n),
            _ => err(format!(
                "`{key}` must be an integer between 0 and {MAX_COUNT}"
            )),
        },
    }
}

/// [`num`] for a count whose presence is part of a row's schema.
fn req_num(v: &JsonValue, key: &str, what: &str) -> Result<u64, EvidenceError> {
    if v.get(key).is_none() {
        return err(format!("{what}: missing `{key}`"));
    }
    num(v, key)
}

/// [`num`] for a field that may be absent, where absent means `None` rather
/// than 0 (an unobserved entry is not an entry that measured nothing).
fn opt_num(v: &JsonValue, key: &str) -> Result<Option<u64>, EvidenceError> {
    match v.get(key) {
        None => Ok(None),
        Some(_) => num(v, key).map(Some),
    }
}

fn schema(v: &JsonValue, want: &str, path: &Path) -> Result<(), EvidenceError> {
    if text(v, "schema") == want {
        Ok(())
    } else {
        err(format!("{} must have schema {want:?}", path.display()))
    }
}

fn load_spec(path: &Path, binding_bytes: Option<&[u8]>) -> Result<SpecFacts, EvidenceError> {
    let source = read_capped(path, MAX_MANIFEST_BYTES)?;
    load_spec_bytes(&source, binding_bytes)
}

fn load_spec_bytes(
    source: &[u8],
    binding_bytes: Option<&[u8]>,
) -> Result<SpecFacts, EvidenceError> {
    load_spec_bytes_inner(source, binding_bytes, None)
}

fn load_spec_bytes_with_checked_roles(
    source: &[u8],
    binding_bytes: Option<&[u8]>,
    role_plan: Option<CheckedStateRolePlan>,
) -> Result<SpecFacts, EvidenceError> {
    load_spec_bytes_inner(source, binding_bytes, Some(role_plan))
}

fn load_spec_bytes_inner(
    source: &[u8],
    binding_bytes: Option<&[u8]>,
    checked_roles: Option<Option<CheckedStateRolePlan>>,
) -> Result<SpecFacts, EvidenceError> {
    if source.len() as u64 > MAX_MANIFEST_BYTES {
        return err(format!(
            "Warrant snapshot exceeds the {MAX_MANIFEST_BYTES}-byte limit"
        ));
    }
    let doc = SourceDocument::admit(source, SourceLimits::default())
        .map_err(|e| EvidenceError(format!("spec admission: {e:?}")))?;
    let layout = capture_layout(&doc, LayoutLimits::default())
        .map_err(|e| EvidenceError(format!("spec layout: {e:?}")))?;
    let file: WarrantFile<'_> = parse_document(&layout, &doc, ParserLimits::default())
        .map_err(|e| EvidenceError(format!("spec parse: {e:?}")))?;
    let checked =
        check_warrant(&file).map_err(|e| EvidenceError(format!("spec typecheck: {e:?}")))?;
    let mut facts = SpecFacts {
        module: file.name.to_string(),
        sha256: sha256_hex(source),
        ..SpecFacts::default()
    };
    if let Some(binding_bytes) = binding_bytes {
        let binding_text = std::str::from_utf8(binding_bytes)
            .map_err(|_| EvidenceError("evidence.bindings is not UTF-8".into()))?;
        let bindings = parse_evidence_bindings(binding_text)
            .map_err(|e| EvidenceError(format!("evidence.bindings: {e}")))?;
        if !bindings.state_roles.is_empty() {
            let plan = match checked_roles {
                Some(Some(plan)) => plan,
                Some(None) => {
                    return err("source-checked planner omitted declared state roles");
                }
                None => derive_checked_state_roles(
                    &file,
                    &checked,
                    &bindings,
                    EvidenceSourceContext {
                        warrant: &doc,
                        bindings: binding_bytes,
                    },
                    &facts.sha256,
                )
                .map_err(|e| EvidenceError(format!("checked by-value roles: {e}")))?,
            };
            if plan.roles.is_empty()
                || plan.spec_sha256 != facts.sha256
                || plan.bindings_sha256 != sha256_hex(binding_bytes)
            {
                return err("source-checked role plan identity does not match exact inputs");
            }
            if plan.roles.len() > crate::report::MAX_REPORT_LIST {
                return err(format!(
                    "checked by-value role count exceeds the {}-row report limit",
                    crate::report::MAX_REPORT_LIST
                ));
            }
            facts.state_roles = Some(plan);
        } else if checked_roles.is_some_and(|roles| roles.is_some()) {
            return err("source-checked planner returned roles absent from exact bindings");
        }
    }
    let op_names: BTreeSet<&str> = file
        .declarations
        .iter()
        .filter_map(|d| match d {
            Declaration::Op(o) => Some(o.name),
            _ => None,
        })
        .collect();
    let names_set: std::collections::HashSet<&str> = op_names.iter().copied().collect();
    for c in classify_claims(&file).map_err(|e| EvidenceError(format!("spec claims: {e}")))? {
        match c.kind {
            ClaimKind::Subject => {
                let primary = c.primary_op.ok_or_else(|| {
                    EvidenceError(format!("subject claim `{}` has no applied operation", c.id))
                })?;
                facts.claims.push((c.id.to_string(), primary));
                facts
                    .claim_operations
                    .push((c.id.to_string(), c.operations));
            }
            ClaimKind::Lemma => facts.model_lemmas.push(c.id.to_string()),
        }
    }
    for d in &file.declarations {
        match d {
            Declaration::Example(ex) => {
                let op = find_operation_in_expr(&ex.body, &names_set).unwrap_or("");
                facts.examples.push((ex.name.to_string(), op.to_string()));
                facts.example_operations.push((
                    ex.name.to_string(),
                    coding_adventures_warrant_grammar::codegen::find_all_operations_in_expr(
                        &ex.body, &names_set,
                    )
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                ));
            }
            Declaration::Vectors(v) => {
                facts.table_operations.push((
                    v.name.to_string(),
                    coding_adventures_warrant_grammar::codegen::find_all_operations_in_expr(
                        &v.holds, &names_set,
                    )
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                ));
            }
            Declaration::Op(o) => {
                let has_secret = file.declarations.iter().any(|x| {
                    matches!(x, Declaration::Labels(l) if l.name == o.name && l.rows.iter().any(|r| r.is_secret))
                });
                let has_steps_bound = file.declarations.iter().any(|x| {
                    matches!(x, Declaration::Bound(b) if b.name == o.name && b.rows.iter().any(|r| r.name == "steps"))
                });
                let has_bound_row = |row: &str| {
                    file.declarations.iter().any(|x| {
                        matches!(x, Declaration::Bound(b) if b.name == o.name && b.rows.iter().any(|r| r.name == row))
                    })
                };
                let (has_output_bound, has_heap_bound) =
                    (has_bound_row("output"), has_bound_row("heap"));
                let has_postcondition = file.declarations.iter().any(
                    |decl| matches!(decl, Declaration::Ensures(ensures) if ensures.op == o.name),
                );
                let postcondition_rows = file
                    .declarations
                    .iter()
                    .find_map(|decl| match decl {
                        Declaration::Ensures(ensures) if ensures.op == o.name => {
                            Some(ensures.rows.len())
                        }
                        _ => None,
                    })
                    .unwrap_or(0);
                let labelled = |param: &str| {
                    file.declarations.iter().any(|x| {
                        matches!(x, Declaration::Labels(l) if l.name == o.name
                            && l.rows.iter().any(|r| r.name.segments.first() == Some(&param)))
                    })
                };
                let labelled_public = !has_secret && o.params.iter().all(|p| labelled(p.name));
                facts.ops.push(OpFacts {
                    name: o.name.to_string(),
                    has_secret,
                    has_steps_bound,
                    has_output_bound,
                    has_heap_bound,
                    has_postcondition,
                    postcondition_rows,
                    labelled_public,
                });
            }
            _ => {}
        }
    }
    Ok(facts)
}

/// Validate one immutable host-evidence snapshot without loading the full
/// assurance sidecars. This returns only source-registered points and the
/// bounded diagnostics described by the supplied manifest; it does not
/// authenticate execution or publish assurance strength.
pub fn validate_host_snapshot(
    input: HostSnapshotInput<'_>,
) -> Result<ValidatedHostRun, EvidenceError> {
    let package_name = input
        .package_id
        .strip_prefix("rust/")
        .filter(|name| {
            !name.is_empty()
                && name.len() <= 255
                && !name.contains('/')
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        })
        .ok_or_else(|| EvidenceError("host package identity must be rust/<package>".into()))?;
    if !is_package_spec_path(package_name, input.expected_spec_path) {
        return err("host logical spec path is not the canonical package assembly");
    }
    if input.spec_bytes.len() as u64 > MAX_MANIFEST_BYTES
        || input
            .bindings_bytes
            .is_some_and(|b| b.len() as u64 > MAX_MANIFEST_BYTES)
    {
        return err("host spec or bindings snapshot exceeds the 16 MiB limit");
    }
    let (manifest, manifest_sha256) =
        parse_json_snapshot("host test manifest", input.test_manifest)?;
    schema(
        &manifest,
        "warrant-test-evidence-v1",
        Path::new("host test manifest"),
    )?;
    if manifest.get("state_role_summaries").is_some()
        || manifest.get("operation_summaries").is_some()
    {
        return err("host manifest may not supply derived summaries");
    }
    let source_tree = parse_warrant_source_frame(input.source_frame)
        .map_err(|e| EvidenceError(format!("host source frame: {e}")))?;
    // Keep the validated parse live through this check so malformed framing
    // cannot be reduced to a digest-only identity. In particular, check its
    // 128 MiB frame cap before hashing a caller-supplied source slice.
    let _validated_source_file_count = source_tree.files.len();
    let (source_sha256, spec_sha256, bindings_sha256) = (
        sha256_hex(input.source_frame),
        sha256_hex(input.spec_bytes),
        input.bindings_bytes.map(sha256_hex),
    );

    for (name, got, expected) in [
        ("spec", spec_sha256.as_str(), input.expected.spec_sha256),
        (
            "source frame",
            source_sha256.as_str(),
            input.expected.source_frame_sha256,
        ),
        (
            "test manifest",
            manifest_sha256.as_str(),
            input.expected.test_manifest_sha256,
        ),
    ] {
        if expected.is_some_and(|want| !is_sha256(want)) {
            return err(format!("trusted host {name} digest is malformed"));
        }
        if expected.is_some_and(|want| want != got) {
            return err(format!(
                "host {name} digest does not match trusted expectation"
            ));
        }
    }
    match (bindings_sha256.as_deref(), input.expected.bindings_sha256) {
        (Some(_), Some(expected)) if !is_sha256(expected) => {
            return err("trusted host bindings digest is malformed");
        }
        (Some(got), Some(expected)) if got != expected => {
            return err("host bindings digest does not match trusted expectation");
        }
        (None, Some(_)) => return err("trusted bindings digest supplied without bindings bytes"),
        _ => {}
    }

    let spec_path = req_text(&manifest, "spec", "host test manifest")?;
    if spec_path != input.expected_spec_path
        || !portable_logical_spec_path(input.expected_spec_path)
    {
        return err("host manifest does not name the caller-trusted logical Warrant path");
    }
    if req_text(&manifest, "spec_sha256", "host test manifest")? != spec_sha256 {
        return err("host test manifest spec_sha256 does not match the exact Warrant snapshot");
    }
    if req_text(&manifest, "source_sha256", "host test manifest")? != source_sha256 {
        return err("host test manifest source_sha256 does not match the exact source frame");
    }
    let manifest_module = req_text(&manifest, "module", "host test manifest")?;
    let plan = match input.bindings_bytes {
        Some(raw_bindings) => Some(host_registration_plan(
            input.package_id,
            input.expected_spec_path,
            input.spec_bytes,
            raw_bindings,
        )?),
        None => None,
    };
    let spec = if let Some(plan) = &plan {
        load_spec_bytes_with_checked_roles(
            input.spec_bytes,
            input.bindings_bytes,
            plan.state_role_plan().cloned(),
        )?
    } else {
        load_spec_bytes(input.spec_bytes, input.bindings_bytes)?
    };
    if manifest_module != spec.module {
        return err("host test manifest module does not match the checked Warrant module");
    }

    let mut seen = BTreeSet::new();
    let mut pinned = BTreeMap::new();
    let parsed = parse_test_entries(&manifest, &mut seen, &mut pinned)?;
    if let Some(plan) = &plan {
        validate_host_registration_details(&manifest, plan)?;
    }
    check_mixed_observations(&spec, &parsed.tests)?;
    check_state_role_observations(
        &spec,
        &parsed.tests,
        &parsed.state_role_observations,
        mixed_observation_profile(&spec),
    )?;
    if let Some(plan) = &plan {
        validate_parent_verdict_consistency(
            &spec,
            plan.state_role_plan(),
            &parsed.tests,
            &parsed.state_role_observations,
        )?;
    }

    let state_role_bindings_sha256 = opt_sha256(
        &manifest,
        "state_role_bindings_sha256",
        "host test manifest",
    )?;
    let derived_bindings_sha256 = spec
        .state_roles
        .as_ref()
        .map(|plan| plan.bindings_sha256.as_str());
    if state_role_bindings_sha256.as_deref() != derived_bindings_sha256 {
        return err("host state_role_bindings_sha256 does not match checked raw bindings");
    }

    let points = if let Some(plan) = &plan {
        if parsed.tests.len() != plan.registrations().len() {
            return err(format!(
                "host test manifest has {} rows; source registration plan requires {}",
                parsed.tests.len(),
                plan.registrations().len()
            ));
        }
        let mut points = Vec::with_capacity(parsed.tests.len());
        for (test, registration) in parsed.tests.iter().zip(plan.registrations()) {
            if test.id != registration.id()
                || test.kind != registration.kind()
                || test.claim != registration.claim()
                || test.op != registration.op()
            {
                return err(format!(
                    "host test row `{}` does not match its source registration",
                    test.id
                ));
            }
            if test.verdict != "pass" && test.verdict != "fail" {
                return err(format!("host test row `{}` has invalid verdict", test.id));
            }
            if test.kind == "example" && test.cases != 1 {
                return err(format!(
                    "host example `{}` must record its single registered case",
                    test.id
                ));
            }
            let calls = plan
                .source_calls(registration)
                .ok_or_else(|| EvidenceError("registration plan has an invalid call set".into()))?
                .iter()
                .map(|index| {
                    plan.operation_names()
                        .get(*index as usize)
                        .cloned()
                        .ok_or_else(|| {
                            EvidenceError("registration plan has an invalid call index".into())
                        })
                })
                .collect::<Result<Vec<_>, _>>()?;
            points.push(ValidatedHostPoint {
                id: test.id.clone(),
                kind: test.kind.clone(),
                claim: test.claim.clone(),
                op: test.op.clone(),
                verdict: test.verdict.clone(),
                calls,
                credit: registration.credit(),
            });
        }
        Some(points)
    } else {
        // Legacy manifests without bindings have no authoritative selector for
        // registered controls or generated profile options. They are retained
        // as NoRoles metadata only, never exposed as validated points.
        None
    };

    let operation_observations = if points.is_some() {
        if !mixed_observation_profile(&spec) {
            None
        } else {
            let mut rows: Vec<_> = parsed
                .tests
                .iter()
                .filter_map(|test| test.operation_observations.as_ref())
                .flat_map(|rows| rows.iter().cloned())
                .collect();
            rows.sort_by(|a, b| a.test_id.cmp(&b.test_id));
            Some(rows)
        }
    } else {
        None
    };
    let (state_role_observations, state_role_summaries) = if points.is_some() {
        if let Some(role_plan) = &spec.state_roles {
            let mut observations: Vec<_> = parsed
                .state_role_observations
                .values()
                .filter_map(Option::as_ref)
                .flat_map(|rows| rows.iter().cloned())
                .collect();
            observations.sort_by(|a, b| a.test_id.cmp(&b.test_id));
            let by_test = parsed
                .state_role_observations
                .iter()
                .filter_map(|(id, rows)| rows.as_ref().map(|rows| (id.clone(), rows.clone())))
                .collect();
            let summaries = role_plan
                .roles
                .iter()
                .map(|role| derive_state_role_summary(role, &parsed.tests, &by_test, &spec.module))
                .collect();
            (Some(observations), Some(summaries))
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    let fingerprint = host_snapshot_fingerprint(
        input.package_id,
        input.expected_spec_path,
        &spec_sha256,
        bindings_sha256.as_deref(),
        &source_sha256,
        &manifest_sha256,
    );
    Ok(ValidatedHostRun {
        package_id: input.package_id.to_string(),
        spec_path: input.expected_spec_path.to_string(),
        spec_sha256,
        bindings_sha256,
        source_frame_sha256: source_sha256,
        test_manifest_sha256: manifest_sha256,
        fingerprint,
        points,
        operation_observations,
        state_role_observations,
        state_role_summaries,
    })
}

fn portable_logical_spec_path(path: &str) -> bool {
    path.len() <= 16 * 1024
        && path.starts_with("code/specs/")
        && path.ends_with(".warrant")
        && !path.contains('\\')
        && !path.contains(':')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn host_registration_plan(
    package_id: &str,
    expected_spec_path: &str,
    spec_bytes: &[u8],
    raw_bindings: &[u8],
) -> Result<EvidenceRegistrationPlan, EvidenceError> {
    let warrant = SourceDocument::admit(spec_bytes, SourceLimits::default())
        .map_err(|e| EvidenceError(format!("spec admission: {e:?}")))?;
    let layout = capture_layout(&warrant, LayoutLimits::default())
        .map_err(|e| EvidenceError(format!("spec layout: {e:?}")))?;
    let file: WarrantFile<'_> = parse_document(&layout, &warrant, ParserLimits::default())
        .map_err(|e| EvidenceError(format!("spec parse: {e:?}")))?;
    let checked =
        check_warrant(&file).map_err(|e| EvidenceError(format!("spec typecheck: {e:?}")))?;
    let raw_bindings_text = std::str::from_utf8(raw_bindings)
        .map_err(|_| EvidenceError("evidence.bindings is not UTF-8".into()))?;
    let bindings: EvidenceBindingFile = parse_evidence_bindings(raw_bindings_text)
        .map_err(|e| EvidenceError(format!("evidence.bindings: {e}")))?;
    let package_dir_name = package_id
        .strip_prefix("rust/")
        .ok_or_else(|| EvidenceError("host package identity must be rust/<package>".into()))?;
    let rust_crate_name = package_dir_name.replace('-', "_");
    if bindings.manifest.package != rust_crate_name {
        return err("host package identity does not match parsed evidence.bindings");
    }
    if bindings.spec != expected_spec_path {
        return err("host expected spec path does not match parsed evidence.bindings");
    }
    let options = EvidenceOptions {
        package_crate: bindings.manifest.package.clone(),
        spec_path: bindings.spec.clone(),
        spec_sha256: sha256_hex(spec_bytes),
        seed: bindings.seed,
        property_cases: bindings.property_cases,
        fuzz_iterations: bindings.fuzz_iterations,
        negctl_fuzz_iterations: bindings.negctl_fuzz_iterations,
        exhaustive_budget: bindings.exhaustive_budget,
        arg_types: bindings.arg_types.clone(),
        hosts: bindings.hosts.clone(),
    };
    plan_evidence_registrations(
        &file,
        &checked,
        &bindings,
        &options,
        EvidenceSourceContext {
            warrant: &warrant,
            bindings: raw_bindings,
        },
    )
    .map_err(|e| EvidenceError(format!("source registration plan: {e:?}")))
}

/// Validate registration metadata that the legacy `TestEntry` projection
/// intentionally omits.  The writer records the selected fault and target on
/// negative-control rows; keeping this check on the raw snapshot prevents a
/// mutated or stripped control selector from being mistaken for the
/// source-derived registration.
fn validate_host_registration_details(
    manifest: &JsonValue,
    plan: &EvidenceRegistrationPlan,
) -> Result<(), EvidenceError> {
    let rows = manifest
        .get("tests")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| EvidenceError("host test manifest has no tests array".into()))?;
    if rows.len() != plan.registrations().len() {
        return err("host raw test rows do not match the source registration count");
    }
    for (row, registration) in rows.iter().zip(plan.registrations()) {
        for (field, expected) in [
            ("id", registration.id()),
            ("kind", registration.kind()),
            ("claim", registration.claim()),
            ("op", registration.op()),
        ] {
            if row.get(field).and_then(JsonValue::as_str) != Some(expected) {
                return err(format!(
                    "host test row `{}` has missing or mismatched string `{field}`",
                    registration.id()
                ));
            }
        }
        let fault = row.get("fault");
        let target = row.get("target");
        if registration.kind() == "negctl" {
            let expected_fault = registration.fault().ok_or_else(|| {
                EvidenceError("negative-control registration has no fault".into())
            })?;
            let expected_target = registration.control_target().ok_or_else(|| {
                EvidenceError("negative-control registration has no target".into())
            })?;
            if fault.and_then(JsonValue::as_str) != Some(expected_fault)
                || target.and_then(JsonValue::as_str) != Some(expected_target)
            {
                return err(format!(
                    "host negative-control row `{}` does not match its source fault and target",
                    registration.id()
                ));
            }
        } else if registration.kind() == "driver" {
            // The current driver writer does not emit these fields, but if a
            // future wire revision includes them, they must still agree with
            // the exact planned obligation.
            if let Some(value) = fault {
                if registration.fault().is_none() || value.as_str() != registration.fault() {
                    return err(format!(
                        "host driver row `{}` has a fault outside its source registration",
                        registration.id()
                    ));
                }
            }
            if let Some(value) = target {
                if registration.control_target().is_none()
                    || value.as_str() != registration.control_target()
                {
                    return err(format!(
                        "host driver row `{}` has a target outside its source registration",
                        registration.id()
                    ));
                }
            }
        } else if fault.is_some() || target.is_some() {
            return err(format!(
                "host non-control row `{}` has unexpected fault or target metadata",
                registration.id()
            ));
        }
    }
    Ok(())
}

/// Enforce the E8a producer-known relationship between registered parent
/// verdicts and their validated role observations. Both the host snapshot API
/// and full report path call this predicate after checking row shape and source
/// identity.
fn validate_parent_verdict_consistency(
    spec: &SpecFacts,
    role_plan: Option<&CheckedStateRolePlan>,
    tests: &[TestEntry],
    by_test: &BTreeMap<String, Option<Vec<StateRoleObservation>>>,
) -> Result<(), EvidenceError> {
    let Some(role_plan) = role_plan else {
        return Ok(());
    };
    let roles_by_op: BTreeMap<&str, &CheckedStateRole> = role_plan
        .roles
        .iter()
        .map(|role| (role.op.as_str(), role))
        .collect();
    for test in tests {
        if test.verdict != "pass" && test.verdict != "fail" {
            return err(format!(
                "{} has invalid verdict for a checked state-role profile",
                test.id
            ));
        }
        let rows = by_test.get(&test.id).and_then(Option::as_ref);
        let Some(rows) = rows else {
            continue;
        };
        for observation in rows {
            let role = roles_by_op
                .get(observation.op.as_str())
                .copied()
                .ok_or_else(|| EvidenceError("validated role row has no checked role".into()))?;
            match role.role {
                coding_adventures_warrant_grammar::binding::StateRole::Step => {
                    let Some(index) = observation.closure_row else {
                        continue;
                    };
                    let Some(index) = index else {
                        continue;
                    };
                    let not_reached = observation.closure_not_reached.unwrap_or(0);
                    if index == 1 && not_reached != 0 {
                        return err(format!(
                            "{} first closure row must reach every eligible completed call",
                            test.id
                        ));
                    }
                    if test.verdict == "pass"
                        && (observation.post_refinement_unavailable.unwrap_or(0) != 0
                            || observation.closure_violated.unwrap_or(0) != 0
                            || observation.closure_unevaluable.unwrap_or(0) != 0
                            || not_reached != 0)
                    {
                        return err(format!(
                            "{} passing parent contradicts its state-role closure counters",
                            test.id
                        ));
                    }
                }
                coding_adventures_warrant_grammar::binding::StateRole::Init => {
                    let Some(identity) = &role.init_example else {
                        continue;
                    };
                    if test.id != format!("warrant/{}/example/{}", spec.module, identity.name) {
                        continue;
                    }
                    let Some(admitted) = observation.init_admitted_completed else {
                        return err(format!(
                            "{} selected initializer is missing admission count",
                            test.id
                        ));
                    };
                    let no_argument = matches!(
                        &identity.argument,
                        coding_adventures_warrant_grammar::evidence::state_roles::InitArgumentIdentity::NoArgument
                    );
                    if no_argument && admitted != observation.calls_completed {
                        return err(format!(
                            "{} zero-argument initializer admission count must equal completed calls",
                            test.id
                        ));
                    }
                    if test.verdict != "pass" {
                        continue;
                    }
                    if observation.calls_attempted != 1 || observation.calls_completed != 1 {
                        return err(format!(
                            "{} passing selected initializer must record exactly one attempted and completed call",
                            test.id
                        ));
                    }
                    if no_argument && admitted != 1 {
                        return err(format!(
                            "{} passing zero-argument initializer must record one admitted call",
                            test.id
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

fn host_snapshot_fingerprint(
    package_id: &str,
    spec_path: &str,
    spec_sha256: &str,
    bindings_sha256: Option<&str>,
    source_sha256: &str,
    manifest_sha256: &str,
) -> String {
    let fields = [
        package_id,
        spec_path,
        spec_sha256,
        bindings_sha256.unwrap_or(""),
        source_sha256,
        manifest_sha256,
    ];
    let mut bytes = b"ca-host-run-v1\0".to_vec();
    for field in fields {
        bytes.extend_from_slice(&(field.len() as u64).to_le_bytes());
        bytes.extend_from_slice(field.as_bytes());
    }
    sha256_hex(&bytes)
}

fn mixed_observation_profile(spec: &SpecFacts) -> bool {
    spec.ops.iter().any(|op| op.has_postcondition)
        && spec
            .ops
            .iter()
            .any(|op| op.has_heap_bound || op.has_output_bound)
}

fn expected_test_operations(
    test: &TestEntry,
    spec: &SpecFacts,
) -> Result<Vec<String>, EvidenceError> {
    let called = expected_test_called_operations(test, spec)?;
    let called: BTreeSet<&str> = called.iter().map(String::as_str).collect();
    Ok(spec
        .ops
        .iter()
        .filter(|op| {
            called.contains(op.name.as_str())
                && (op.has_heap_bound || op.has_output_bound || op.has_postcondition)
        })
        .map(|op| op.name.clone())
        .collect())
}

fn expected_test_called_operations(
    test: &TestEntry,
    spec: &SpecFacts,
) -> Result<Vec<String>, EvidenceError> {
    let prefix = format!("warrant/{}/", spec.module);
    let id_suffix = test.id.strip_prefix(&prefix).ok_or_else(|| {
        EvidenceError(format!(
            "{} is outside the Warrant module namespace",
            test.id
        ))
    })?;
    let called = match test.kind.as_str() {
        "example" => spec
            .example_operations
            .iter()
            .find(|(name, _)| id_suffix == format!("example/{name}"))
            .map(|(_, ops)| ops.clone())
            .ok_or_else(|| EvidenceError(format!("{} has no checked example call set", test.id)))?,
        "table" => spec
            .table_operations
            .iter()
            .find(|(name, _)| id_suffix == format!("table/{name}"))
            .map(|(_, ops)| ops.clone())
            .ok_or_else(|| EvidenceError(format!("{} has no checked table call set", test.id)))?,
        "exhaustive" | "property" | "fuzz" if test.claim.ends_with("/post") => {
            vec![test.op.clone()]
        }
        "exhaustive" | "property" | "fuzz" if test.claim.ends_with("/output-bound") => {
            vec![test.op.clone()]
        }
        "exhaustive" | "property" | "fuzz" => spec
            .claim_operations
            .iter()
            .find(|(name, _)| name == &test.claim)
            .map(|(_, ops)| ops.clone())
            .ok_or_else(|| EvidenceError(format!("{} has no checked claim call set", test.id)))?,
        _ => return err(format!("{} is not a positive registered test", test.id)),
    };

    let called: BTreeSet<&str> = called.iter().map(String::as_str).collect();
    Ok(spec
        .ops
        .iter()
        .filter(|op| called.contains(op.name.as_str()))
        .map(|op| op.name.clone())
        .collect())
}

fn check_state_role_observations(
    spec: &SpecFacts,
    tests: &[TestEntry],
    by_test: &BTreeMap<String, Option<Vec<StateRoleObservation>>>,
    mixed: bool,
) -> Result<(), EvidenceError> {
    let Some(plan) = &spec.state_roles else {
        if by_test.values().any(Option::is_some) {
            return err("state_role_observations appear without checked source roles");
        }
        return Ok(());
    };
    let b1_by_test: BTreeMap<(&str, &str), &OperationObservation> = tests
        .iter()
        .filter_map(|test| test.operation_observations.as_ref())
        .flat_map(|rows| rows.iter())
        .map(|row| ((row.test_id.as_str(), row.op.as_str()), row))
        .collect();
    let positive_kinds = ["example", "table", "exhaustive", "property", "fuzz"];
    for test in tests {
        let positive = positive_kinds.contains(&test.kind.as_str());
        let recorded = by_test.get(&test.id).and_then(Option::as_ref);
        if !positive {
            if recorded.is_some() {
                return err(format!(
                    "{} carries state-role observations outside positive tests",
                    test.id
                ));
            }
            continue;
        }
        let rows = recorded.ok_or_else(|| {
            EvidenceError(format!(
                "{} is missing its required state_role_observations array",
                test.id
            ))
        })?;
        let calls = expected_test_called_operations(test, spec)?;
        let expected: Vec<&CheckedStateRole> = plan
            .roles
            .iter()
            .filter(|role| calls.iter().any(|called| called == &role.op))
            .collect();
        if rows.len() != expected.len()
            || rows
                .iter()
                .zip(expected.iter())
                .any(|(row, role)| row.op != role.op)
        {
            return err(format!(
                "{} state-role roster {:?} does not match its source-derived applied-call set {:?}",
                test.id,
                rows.iter().map(|row| row.op.as_str()).collect::<Vec<_>>(),
                expected
                    .iter()
                    .map(|role| role.op.as_str())
                    .collect::<Vec<_>>()
            ));
        }
        for (row, role) in rows.iter().zip(expected) {
            check_state_role_observation(test, row, role, spec, &b1_by_test, mixed)?;
        }
    }
    Ok(())
}

fn check_state_role_observation(
    test: &TestEntry,
    observation: &StateRoleObservation,
    role: &CheckedStateRole,
    spec: &SpecFacts,
    b1_by_test: &BTreeMap<(&str, &str), &OperationObservation>,
    mixed: bool,
) -> Result<(), EvidenceError> {
    let fail = |message: &str| {
        EvidenceError(format!(
            "{} state-role observation for `{}` {message}",
            test.id, role.op
        ))
    };
    if observation.test_id != test.id
        || observation.op != role.op
        || observation.role != role.role.as_str()
        || observation.role_inv != role.role_inv
        || observation.state_type != role.state_type
    {
        return Err(fail(
            "has source identity that differs from the checked role",
        ));
    }
    if observation.calls_completed > observation.calls_attempted {
        return Err(fail("requires 0 <= calls_completed <= calls_attempted"));
    }
    if role.role == coding_adventures_warrant_grammar::binding::StateRole::Step
        && (observation.init_example.is_some()
            || observation.init_example_sha256.is_some()
            || observation.init_config_sha256.is_some()
            || observation.init_config_type.is_some()
            || observation.init_no_argument.is_some()
            || observation.init_admitted_completed.is_some())
    {
        return Err(fail("contains init-only fields"));
    }

    match role.role {
        coding_adventures_warrant_grammar::binding::StateRole::Step => {
            let Some(closure_row) = observation.closure_row else {
                return Err(fail("is missing its closure_row field"));
            };
            match (&role.closure, closure_row) {
                (None, None) => {
                    if observation.closure_row_sha256.is_some()
                        || observation.post_outside_refinement.is_some()
                        || observation.post_refinement_unavailable.is_some()
                        || observation.closure_reached.is_some()
                        || observation.closure_satisfied.is_some()
                        || observation.closure_violated.is_some()
                        || observation.closure_unevaluable.is_some()
                        || observation.closure_not_reached.is_some()
                        || observation.true_antecedent_satisfied.is_some()
                    {
                        return Err(fail("has row counters without a recognized source row"));
                    }
                }
                (Some(identity), Some(index)) if identity.row == index => {
                    if observation.closure_row_sha256.as_deref()
                        != Some(identity.expression_sha256.as_str())
                    {
                        return Err(fail("has a closure-row digest that differs from source"));
                    }
                    let (
                        Some(outside),
                        Some(unavailable),
                        Some(reached),
                        Some(satisfied),
                        Some(violated),
                        Some(unevaluable),
                        Some(not_reached),
                        Some(true_sat),
                    ) = (
                        observation.post_outside_refinement,
                        observation.post_refinement_unavailable,
                        observation.closure_reached,
                        observation.closure_satisfied,
                        observation.closure_violated,
                        observation.closure_unevaluable,
                        observation.closure_not_reached,
                        observation.true_antecedent_satisfied,
                    )
                    else {
                        return Err(fail("is missing counters for its source closure row"));
                    };
                    let eligible = observation
                        .calls_completed
                        .checked_sub(outside)
                        .and_then(|value| value.checked_sub(unavailable));
                    let reached_total = satisfied
                        .checked_add(violated)
                        .and_then(|value| value.checked_add(unevaluable));
                    if eligible.is_none()
                        || reached_total != Some(reached)
                        || eligible
                            .is_some_and(|count| count.checked_sub(reached) != Some(not_reached))
                        || true_sat > satisfied
                    {
                        return Err(fail("violates the closure counter equations"));
                    }
                    if mixed {
                        let is_b1_monitored = spec.ops.iter().any(|op| {
                            op.name == role.op
                                && (op.has_heap_bound
                                    || op.has_output_bound
                                    || op.has_postcondition)
                        });
                        if is_b1_monitored {
                            let Some(b1) = b1_by_test.get(&(test.id.as_str(), role.op.as_str()))
                            else {
                                return Err(fail("is missing the overlapping B1 observation"));
                            };
                            let post_rows = b1.post_rows.as_deref().unwrap_or(&[]);
                            let matching =
                                post_rows.iter().find(|candidate| candidate.row == index);
                            if b1.post_outside_refinement != Some(outside)
                                || b1.post_refinement_unavailable != Some(unavailable)
                                || matching.is_none_or(|candidate| {
                                    candidate.satisfied != satisfied
                                        || candidate.violated != violated
                                        || candidate.unevaluable != unevaluable
                                        || candidate.not_reached != not_reached
                                })
                            {
                                return Err(fail("differs from overlapping B1 counters"));
                            }
                        }
                    }
                }
                _ => return Err(fail("closure row identity differs from checked source")),
            }
        }
        coding_adventures_warrant_grammar::binding::StateRole::Init => {
            if observation.closure_row.is_some()
                || observation.closure_row_sha256.is_some()
                || observation.post_outside_refinement.is_some()
                || observation.post_refinement_unavailable.is_some()
                || observation.closure_reached.is_some()
                || observation.closure_satisfied.is_some()
                || observation.closure_violated.is_some()
                || observation.closure_unevaluable.is_some()
                || observation.closure_not_reached.is_some()
                || observation.true_antecedent_satisfied.is_some()
            {
                return Err(fail("contains step-only closure fields"));
            }
            let selected = role.init_example.as_ref().is_some_and(|example| {
                test.id == format!("warrant/{}/example/{}", spec.module, example.name)
            });
            if selected {
                let Some(identity) = role.init_example.as_ref() else {
                    return Err(fail(
                        "has a selected-example observation without a source selector",
                    ));
                };
                if observation.init_example.as_deref() != Some(identity.name.as_str())
                    || observation.init_example_sha256.as_deref()
                        != Some(identity.expression_sha256.as_str())
                {
                    return Err(fail(
                        "has initializer witness identity that differs from source",
                    ));
                }
                let argument_matches = match &identity.argument {
                    coding_adventures_warrant_grammar::evidence::state_roles::InitArgumentIdentity::NoArgument => {
                        observation.init_no_argument == Some(true)
                            && observation.init_config_sha256.is_none()
                            && observation.init_config_type.is_none()
                    }
                    coding_adventures_warrant_grammar::evidence::state_roles::InitArgumentIdentity::Ground {
                        config_sha256,
                        config_type,
                    } => {
                        observation.init_no_argument.is_none()
                            && observation.init_config_sha256.as_deref()
                                == Some(config_sha256.as_str())
                            && observation.init_config_type.as_deref()
                                == Some(config_type.as_str())
                    }
                };
                if !argument_matches {
                    return Err(fail(
                        "initializer argument marker or configuration identity differs from source",
                    ));
                }
                let Some(admitted) = observation.init_admitted_completed else {
                    return Err(fail(
                        "is missing init_admitted_completed on its selected example",
                    ));
                };
                if admitted > observation.calls_completed
                    || observation.calls_completed > observation.calls_attempted
                    || observation.calls_attempted > 1
                {
                    return Err(fail("violates the selected initializer call bounds"));
                }
            } else if observation.init_example.is_some()
                || observation.init_example_sha256.is_some()
                || observation.init_config_sha256.is_some()
                || observation.init_config_type.is_some()
                || observation.init_no_argument.is_some()
                || observation.init_admitted_completed.is_some()
            {
                return Err(fail(
                    "has initializer witness fields outside the selected example",
                ));
            }
        }
    }
    if mixed {
        let is_b1_monitored = spec.ops.iter().any(|op| {
            op.name == role.op && (op.has_heap_bound || op.has_output_bound || op.has_postcondition)
        });
        if is_b1_monitored {
            let Some(b1) = b1_by_test.get(&(test.id.as_str(), role.op.as_str())) else {
                return Err(fail("is missing the overlapping B1 observation"));
            };
            if b1.calls_attempted != observation.calls_attempted
                || b1.calls_completed != observation.calls_completed
            {
                return Err(fail("differs from overlapping B1 A/C counters"));
            }
            if role.role == coding_adventures_warrant_grammar::binding::StateRole::Init
                && observation.init_admitted_completed.is_some()
                && spec
                    .ops
                    .iter()
                    .any(|op| op.name == role.op && op.has_postcondition)
            {
                let (Some(outside), Some(unavailable)) =
                    (b1.post_outside_refinement, b1.post_refinement_unavailable)
                else {
                    return Err(fail("is missing overlapping B1 refinement counters"));
                };
                let admitted = b1
                    .calls_completed
                    .checked_sub(outside)
                    .and_then(|value| value.checked_sub(unavailable));
                if admitted != observation.init_admitted_completed {
                    return Err(fail(
                        "initializer admission differs from overlapping B1 counters",
                    ));
                }
            }
        }
    }
    Ok(())
}

fn derive_state_role_summary(
    role: &CheckedStateRole,
    tests: &[TestEntry],
    observations: &BTreeMap<String, Vec<StateRoleObservation>>,
    module: &str,
) -> crate::report::StateRoleSummary {
    use coding_adventures_warrant_grammar::binding::StateRole;
    let mut summary = crate::report::StateRoleSummary {
        op: role.op.clone(),
        role: role.role.as_str().to_string(),
        role_inv: role.role_inv.clone(),
        state_type: role.state_type.clone(),
        closure_row: None,
        closure_row_sha256: None,
        init_example: None,
        init_example_sha256: None,
        init_config_sha256: None,
        init_config_type: None,
        init_no_argument: None,
        closure: None,
        init: None,
    };
    match role.role {
        StateRole::Step => {
            let mut has_passing_witness = false;
            let mut contrary = role.closure.is_none();
            if let Some(identity) = &role.closure {
                summary.closure_row = Some(Some(identity.row));
                summary.closure_row_sha256 = Some(identity.expression_sha256.clone());
                for test in tests {
                    let Some(row) = observations
                        .get(&test.id)
                        .and_then(|rows| rows.iter().find(|row| row.op == role.op))
                    else {
                        continue;
                    };
                    if row.closure_violated.unwrap_or(0) > 0
                        || row.closure_unevaluable.unwrap_or(0) > 0
                        || row.post_refinement_unavailable.unwrap_or(0) > 0
                    {
                        contrary = true;
                    }
                    if test.verdict == "pass" && row.true_antecedent_satisfied.unwrap_or(0) > 0 {
                        has_passing_witness = true;
                    }
                }
            }
            summary.closure = Some(if has_passing_witness && !contrary {
                "evidenced".into()
            } else {
                "open".into()
            });
        }
        StateRole::Init => {
            let mut evidenced = false;
            if let Some(identity) = &role.init_example {
                summary.init_example = Some(identity.name.clone());
                summary.init_example_sha256 = Some(identity.expression_sha256.clone());
                match &identity.argument {
                    coding_adventures_warrant_grammar::evidence::state_roles::InitArgumentIdentity::NoArgument => {
                        summary.init_no_argument = Some(true);
                    }
                    coding_adventures_warrant_grammar::evidence::state_roles::InitArgumentIdentity::Ground {
                        config_sha256,
                        config_type,
                    } => {
                        summary.init_config_sha256 = Some(config_sha256.clone());
                        summary.init_config_type = Some(config_type.clone());
                    }
                }
                for test in tests {
                    if test.id != format!("warrant/{module}/example/{}", identity.name) {
                        continue;
                    }
                    evidenced = test.verdict == "pass"
                        && observations
                            .get(&test.id)
                            .and_then(|rows| rows.iter().find(|row| row.op == role.op))
                            .is_some_and(|row| {
                                row.calls_attempted == 1
                                    && row.calls_completed == 1
                                    && row.init_admitted_completed == Some(1)
                            });
                }
            }
            summary.init = Some(if evidenced {
                "evidenced".into()
            } else {
                "not-stated".into()
            });
        }
    }
    summary
}

/// Match an operation-bearing diagnostic template in either plain source
/// notation or the Warrant renderer's backtick-quoted identifier notation.
fn operation_note_starts_with(note: &str, prefix: &str, op: &str, suffix: &str) -> bool {
    note.starts_with(&format!("{prefix}{op}{suffix}"))
        || note.starts_with(&format!("{prefix}`{op}`{suffix}"))
}

fn check_operation_observation_shape(
    test: &TestEntry,
    observation: &OperationObservation,
    op: &OpFacts,
) -> Result<(), EvidenceError> {
    let label = format!("{} operation `{}`", test.id, observation.op);
    let fail = |message: String| EvidenceError(format!("{label}: {message}"));
    let a = observation.calls_attempted;
    let c = observation.calls_completed;
    let r = observation.host_unreachable;
    if c > a || r > a - c {
        return Err(fail("requires 0 <= C <= A and 0 <= R <= A-C".into()));
    }

    let observed_heap = op.has_heap_bound || op.has_output_bound;
    if observation.worker_entered.is_some() != observed_heap
        || observation.heap_measurements.is_some() != observed_heap
        || observation.max_peak.is_some() != observed_heap
    {
        return Err(fail(
            "heap observation fields do not match the source declaration".into(),
        ));
    }
    if let Some(w) = observation.worker_entered {
        let h = observation.heap_measurements.expect("checked as a group");
        let peak = observation.max_peak.expect("checked as a group");
        if h > w || w > a || (h == 0 && peak.is_some()) || (h > 0 && peak.is_none()) {
            return Err(fail(
                "requires H <= W <= A and max_peak is null iff H is zero".into(),
            ));
        }
    }
    if observation.heap_bound_checks.is_some() != op.has_heap_bound
        || observation.heap_bound_violations.is_some() != op.has_heap_bound
    {
        return Err(fail(
            "heap comparison fields do not match the declared heap bound".into(),
        ));
    }
    if let Some(checks) = observation.heap_bound_checks {
        let violations = observation.heap_bound_violations.unwrap();
        if Some(checks) != observation.heap_measurements || violations > checks {
            return Err(fail(
                "requires every finalized peak to be checked and V <= B = H".into(),
            ));
        }
    }

    if observation.post_outside_refinement.is_some() != op.has_postcondition
        || observation.post_refinement_unavailable.is_some() != op.has_postcondition
        || observation.post_rows.is_some() != op.has_postcondition
    {
        return Err(fail(
            "postcondition fields do not match the source declaration".into(),
        ));
    }
    if let Some(outside) = observation.post_outside_refinement {
        let unavailable = observation.post_refinement_unavailable.unwrap();
        let eligible = c
            .checked_sub(outside)
            .and_then(|n| n.checked_sub(unavailable));
        let eligible = eligible.ok_or_else(|| fail("F + U exceeds C".into()))?;
        let rows = observation.post_rows.as_ref().unwrap();
        if rows.len() != op.postcondition_rows {
            return Err(fail(
                "post_rows length differs from the checked source rows".into(),
            ));
        }
        let mut previous_satisfied = eligible;
        for (index, row) in rows.iter().enumerate() {
            let expected_index = index as u64 + 1;
            if row.row != expected_index {
                return Err(fail(
                    "post_rows are not indexed in source order from one".into(),
                ));
            }
            let reached = row
                .satisfied
                .checked_add(row.violated)
                .and_then(|n| n.checked_add(row.unevaluable))
                .ok_or_else(|| fail("post row count overflow".into()))?;
            if reached != previous_satisfied
                || row.not_reached.checked_add(reached) != Some(eligible)
            {
                return Err(fail(format!(
                    "post row {} has inconsistent reached counts",
                    row.row
                )));
            }
            previous_satisfied = row.satisfied;
        }
    }

    let output_row = ["exhaustive", "property", "fuzz"].contains(&test.kind.as_str())
        && test.claim == format!("{}/output-bound", op.name);
    if observation.output_checks.is_some() != output_row
        || observation.output_passed.is_some() != output_row
        || observation.output_violations.is_some() != output_row
        || observation.output_unevaluable.is_some() != output_row
    {
        return Err(fail(
            "output fields are present only on the designated output-bound row".into(),
        ));
    }
    if output_row && !op.has_output_bound {
        return Err(fail(
            "output-bound telemetry is not declared by the checked source".into(),
        ));
    }
    if let Some(checks) = observation.output_checks {
        let passed = observation.output_passed.unwrap();
        let violations = observation.output_violations.unwrap();
        let unevaluable = observation.output_unevaluable.unwrap();
        if passed
            .checked_add(violations)
            .and_then(|n| n.checked_add(unevaluable))
            != Some(checks)
            || checks != c
        {
            return Err(fail("requires Q = P + X + Y = C".into()));
        }
    }

    let mut previous_failure: Option<u64> = None;
    let mut seen_failures = BTreeSet::new();
    for failure in &observation.monitor_failures {
        if failure.call_index == 0 || failure.call_index > a || failure.note.trim().is_empty() {
            return Err(fail(
                "monitor failure has an invalid call index or empty note".into(),
            ));
        }
        if let Some(call) = previous_failure {
            if failure.call_index < call {
                return Err(fail("monitor failures are not in execution order".into()));
            }
        }
        previous_failure = Some(failure.call_index);
        if (failure.row.is_some() && failure.kind != "postcondition")
            || failure
                .row
                .is_some_and(|row| row == 0 || row as usize > op.postcondition_rows)
        {
            return Err(fail(
                "monitor failure row is absent or invalid for its kind".into(),
            ));
        }
        if ![
            "heap-bound",
            "heap-bound-preflight",
            "allocation-cap",
            "observer-refusal",
            "postcondition",
            "heap-bound-unevaluable",
            "output-bound",
            "output-bound-preflight",
            "output-unevaluable",
        ]
        .contains(&failure.kind.as_str())
        {
            return Err(fail(format!(
                "unknown monitor failure kind `{}`",
                failure.kind
            )));
        }
        let note_matches = match failure.kind.as_str() {
            "heap-bound" => operation_note_starts_with(
                &failure.note,
                "bound-heap-exceeded: ",
                &observation.op,
                " reached ",
            ),
            "heap-bound-preflight" => operation_note_starts_with(
                &failure.note,
                "bound-negative: the heap bound of ",
                &observation.op,
                " ",
            ),
            "allocation-cap" => [
                format!("bound-heap-exceeded: {} asked for ", observation.op),
                format!("bound-heap-exceeded: `{}` asked for ", observation.op),
                format!("bound-heap-exceeded: {} not run, ", observation.op),
                format!("bound-heap-exceeded: `{}` not run, ", observation.op),
            ]
            .iter()
            .any(|prefix| failure.note.starts_with(prefix)),
            "observer-refusal" => failure.note
                == "bound-heap-exceeded: the export's result type has drop glue and is not Clone, so its drop cannot be observed",
            "postcondition" => match failure.row {
                Some(row) => ["postcondition-violated: ", "postcondition-unevaluable: "]
                    .iter()
                    .any(|prefix| {
                        operation_note_starts_with(
                            &failure.note,
                            prefix,
                            &observation.op,
                            &format!(" row {row}"),
                        )
                    }),
                None => operation_note_starts_with(
                    &failure.note,
                    "postcondition-refinement-unevaluable: ",
                    &observation.op,
                    "",
                ),
            },
            "heap-bound-unevaluable" => operation_note_starts_with(
                &failure.note,
                "heap-bound-unevaluable: ",
                &observation.op,
                "",
            ),
            "output-bound" => failure.note.starts_with("output-bound-exceeded:"),
            "output-bound-preflight" => operation_note_starts_with(
                &failure.note,
                "bound-negative: the output bound of ",
                &observation.op,
                " ",
            ),
            "output-unevaluable" => operation_note_starts_with(
                &failure.note,
                "output-unevaluable: ",
                &observation.op,
                " ",
            ),
            _ => false,
        };
        if !note_matches {
            return Err(fail(format!(
                "{} monitor note does not match its kind and operation",
                failure.kind
            )));
        }
        let has_matching_outcome = match failure.kind.as_str() {
            "heap-bound" => observation.heap_bound_violations.unwrap_or(0) > 0,
            "heap-bound-preflight" => a > c,
            "allocation-cap" => observation
                .worker_entered
                .zip(observation.heap_measurements)
                .is_some_and(|(w, h)| w >= h),
            "observer-refusal" => observation
                .worker_entered
                .zip(observation.heap_measurements)
                .is_some_and(|(w, h)| w >= h),
            "postcondition" => match failure.row {
                Some(row) => observation.post_rows.as_ref().is_some_and(|rows| {
                    rows.iter()
                        .any(|r| r.row == row && (r.violated > 0 || r.unevaluable > 0))
                }),
                None => observation.post_refinement_unavailable.unwrap_or(0) > 0,
            },
            "heap-bound-unevaluable" => observation
                .heap_bound_checks
                .zip(observation.heap_bound_violations)
                .is_some_and(|(b, v)| b > v),
            "output-bound" => observation.output_violations.unwrap_or(0) > 0,
            "output-bound-preflight" => observation.output_checks.is_some_and(|q| a > q),
            "output-unevaluable" => observation.output_unevaluable.unwrap_or(0) > 0,
            _ => false,
        };
        if !has_matching_outcome {
            return Err(fail(format!(
                "{} failure has no corresponding nonzero monitor outcome",
                failure.kind
            )));
        }
        let key = (failure.call_index, failure.kind.as_str(), failure.row);
        if !seen_failures.insert(key) {
            return Err(fail(
                "duplicate monitor failure for the same call and outcome".into(),
            ));
        }
    }

    let failures_of = |kind: &str| {
        observation
            .monitor_failures
            .iter()
            .filter(|failure| failure.kind == kind)
            .count() as u64
    };
    if observation.heap_bound_violations.unwrap_or(0) != failures_of("heap-bound")
        || observation.output_violations.unwrap_or(0) != failures_of("output-bound")
        || observation.output_unevaluable.unwrap_or(0) != failures_of("output-unevaluable")
    {
        return Err(fail(
            "monitor failure notes do not match violation counters".into(),
        ));
    }
    let heap_unevaluable = failures_of("heap-bound-unevaluable");
    let cap_or_refusal = failures_of("allocation-cap") + failures_of("observer-refusal");
    let mut terminal_calls = BTreeSet::new();
    for failure in observation
        .monitor_failures
        .iter()
        .filter(|failure| failure.kind == "allocation-cap" || failure.kind == "observer-refusal")
    {
        if !terminal_calls.insert(failure.call_index) {
            return Err(fail(
                "a call has two mutually exclusive observer terminal failures".into(),
            ));
        }
    }
    let mut no_result_monitor_calls = terminal_calls.clone();
    for failure in observation.monitor_failures.iter().filter(|failure| {
        failure.kind == "heap-bound-preflight" || failure.kind == "output-bound-preflight"
    }) {
        if terminal_calls.contains(&failure.call_index) {
            return Err(fail(
                "a call cannot have both a preflight and terminal observer refusal".into(),
            ));
        }
        no_result_monitor_calls.insert(failure.call_index);
    }
    let hard_cap_trips = observation
        .monitor_failures
        .iter()
        .filter(|failure| failure.kind == "allocation-cap" && failure.note.contains(" asked for "))
        .count() as u64;
    if heap_unevaluable
        > observation
            .heap_bound_checks
            .unwrap_or(0)
            .saturating_sub(observation.heap_bound_violations.unwrap_or(0))
        || failures_of("heap-bound-preflight") > a.saturating_sub(c)
        || failures_of("observer-refusal") > observation.heap_measurements.unwrap_or(0)
        || cap_or_refusal > a.saturating_sub(c).saturating_sub(r)
        || failures_of("output-bound-preflight")
            > a.saturating_sub(observation.output_checks.unwrap_or(0))
        || no_result_monitor_calls.len() as u64 > a.saturating_sub(c).saturating_sub(r)
        || hard_cap_trips
            != observation
                .worker_entered
                .unwrap_or(0)
                .saturating_sub(observation.heap_measurements.unwrap_or(0))
    {
        return Err(fail(
            "monitor failure count exceeds its aggregate opportunity".into(),
        ));
    }
    if let Some(rows) = &observation.post_rows {
        for row in rows {
            let failures = observation
                .monitor_failures
                .iter()
                .filter(|failure| failure.kind == "postcondition" && failure.row == Some(row.row))
                .count() as u64;
            if row.violated.saturating_add(row.unevaluable) != failures {
                return Err(fail(format!(
                    "post row {} monitor failures do not match violated/unevaluable counts",
                    row.row
                )));
            }
        }
    }
    if observation.post_refinement_unavailable.unwrap_or(0)
        != observation
            .monitor_failures
            .iter()
            .filter(|failure| failure.kind == "postcondition" && failure.row.is_none())
            .count() as u64
    {
        return Err(fail(
            "post-refinement-unavailable count does not match rowless postcondition failures"
                .into(),
        ));
    }
    let failed_outcome = !observation.monitor_failures.is_empty()
        || observation.heap_bound_violations.unwrap_or(0) > 0
        || observation.post_refinement_unavailable.unwrap_or(0) > 0
        || observation.post_rows.as_ref().is_some_and(|rows| {
            rows.iter()
                .any(|row| row.violated > 0 || row.unevaluable > 0)
        })
        || observation.output_violations.unwrap_or(0) > 0
        || observation.output_unevaluable.unwrap_or(0) > 0;
    if failed_outcome && test.verdict == "pass" {
        return Err(fail(
            "a recorded monitor failure contradicts a passing parent test".into(),
        ));
    }
    if test.verdict == "pass" {
        match test.kind.as_str() {
            "example" | "table" if a != c => {
                return Err(fail("a passing example/table must satisfy A = C".into()));
            }
            "exhaustive" | "property" | "fuzz" if a - c != r => {
                return Err(fail("a passing claim suite must satisfy A - C = R".into()));
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_mixed_observations(spec: &SpecFacts, tests: &[TestEntry]) -> Result<(), EvidenceError> {
    let mixed = mixed_observation_profile(spec);
    let ops: BTreeMap<&str, &OpFacts> = spec.ops.iter().map(|op| (op.name.as_str(), op)).collect();
    let mut failure_bytes = 0usize;
    let mut failure_count = 0usize;
    for test in tests {
        let positive =
            ["example", "table", "exhaustive", "property", "fuzz"].contains(&test.kind.as_str());
        let Some(observations) = &test.operation_observations else {
            if mixed && positive {
                return err(format!(
                    "{} is missing required operation_observations",
                    test.id
                ));
            }
            continue;
        };
        if !mixed || !positive {
            return err(format!(
                "{} carries operation_observations outside the mixed positive profile",
                test.id
            ));
        }
        let expected = expected_test_operations(test, spec)?;
        let actual: Vec<&str> = observations.iter().map(|o| o.op.as_str()).collect();
        let expected_refs: Vec<&str> = expected.iter().map(String::as_str).collect();
        if actual != expected_refs {
            return err(format!(
                "{} operation_observations roster is {actual:?}, expected checked call set {expected_refs:?}",
                test.id
            ));
        }
        for observation in observations {
            let op = ops.get(observation.op.as_str()).ok_or_else(|| {
                EvidenceError(format!(
                    "{} names unknown operation `{}`",
                    test.id, observation.op
                ))
            })?;
            check_operation_observation_shape(test, observation, op)?;
            failure_count = failure_count.saturating_add(observation.monitor_failures.len());
            for failure in &observation.monitor_failures {
                failure_bytes = failure_bytes.saturating_add(monitor_failure_entry_bytes(failure));
            }
        }
        if ["exhaustive", "property", "fuzz"].contains(&test.kind.as_str())
            && test.verdict == "pass"
        {
            let skips = observations.iter().try_fold(0u64, |sum, observation| {
                sum.checked_add(observation.host_unreachable)
            });
            if skips.is_none_or(|skips| skips > test.unreachable_by_type) {
                return err(format!(
                    "{} host-unreachable count exceeds unreachable_by_type",
                    test.id
                ));
            }
        }
    }
    if failure_count > 4096 || failure_bytes > 1024 * 1024 {
        return err("operation monitor failures exceed the 1 MiB manifest limit");
    }
    Ok(())
}

fn monitor_failure_entry_bytes(failure: &crate::report::MonitorFailure) -> usize {
    use coding_adventures_test_bootstrap::manifest::Json;
    let mut fields = BTreeMap::from([
        ("call_index".to_string(), Json::Num(failure.call_index)),
        ("kind".to_string(), Json::Str(failure.kind.clone())),
        ("note".to_string(), Json::Str(failure.note.clone())),
    ]);
    if let Some(row) = failure.row {
        fields.insert("row".into(), Json::Num(row));
    }
    Json::Obj(fields).render().len()
}

/// Does an exception name `unsafe` or foreign-function code?  Any construct
/// whose name mentions either (case-insensitively) counts, so renaming the
/// construct (`Unsafe_Code`, `ffi_call`, `UNSAFE-block`) cannot hide it.
pub fn is_unsafe_bearing(construct: &str) -> bool {
    let c = construct.to_ascii_lowercase();
    c.contains("unsafe") || c.contains("ffi")
}

/// Parse the effect certificate strictly: every field the report relies on must
/// be present and of the right type.  A malformed certificate used to default to
/// "no effects, no exceptions", i.e. clean.
fn load_cert(path: &Path) -> Result<CertFacts, EvidenceError> {
    let v = parse(path)?;
    let what = "effect certificate";
    if v.as_object().is_none() {
        return err(format!("{what} must be a JSON object"));
    }
    let label = req_text(&v, "label", what)?;
    let list = |key: &str| -> Result<&[JsonValue], EvidenceError> {
        match v.get(key) {
            Some(x) => x
                .as_array()
                .ok_or_else(|| EvidenceError(format!("{what}: `{key}` must be an array"))),
            None => err(format!("{what}: missing `{key}`")),
        }
    };
    let mut declared_effects = Vec::new();
    for e in list("declared_effects")? {
        match e.as_str() {
            Some(s) => declared_effects.push(s.to_string()),
            None => {
                return err(format!(
                    "{what}: `declared_effects` entries must be strings"
                ));
            }
        }
    }
    let mut facts = CertFacts {
        label,
        declared_effects,
        ..CertFacts::default()
    };
    for ex in list("banned_construct_exceptions")? {
        if ex.as_object().is_none() {
            return err(format!(
                "{what}: `banned_construct_exceptions` entries must be objects"
            ));
        }
        let construct = req_text(ex, "construct", what)?;
        let why = req_text(ex, "justification", what)?;
        if is_unsafe_bearing(&construct) {
            facts.unsafe_exceptions.push(why);
        } else {
            facts.other_exceptions.push(construct);
        }
    }
    Ok(facts)
}

/// Does Rust source text contain the keyword `unsafe` outside comments and
/// string/char literals?  A small lexer, deliberately conservative: it knows
/// line comments, nested block comments, `"..."`, `b"..."`, `c"..."`, raw
/// strings `r#"..."#` / `br#"..."#` / `cr#"..."#` with any number of `#`, and
/// char/byte literals, and treats every other occurrence of the whole word
/// `unsafe` (including inside attributes and macros) as unsafe code.
///
/// A char literal is exactly `'` + (one escape sequence | one character) + `'`
/// (escapes: `\'` `\"` `\\` `\n` `\r` `\t` `\0` `\xHH` `\u{...}`).  A `'` that
/// does not start a char literal must start a lifetime or label (`'a`,
/// `'static`, `'outer:`).
///
/// **Fails closed** (audit N1): when the lexer cannot positively tokenise the
/// file (unterminated comment, string or char literal, malformed escape, a
/// stray quote), it returns `true`, so a file the checker cannot understand is
/// treated as containing `unsafe` rather than silently skipped.
pub fn has_unsafe_token(src: &str) -> bool {
    scan_unsafe(src).unwrap_or(true)
}

/// `Some(found)` when the whole text tokenised, `None` when it did not.
fn scan_unsafe(src: &str) -> Option<bool> {
    let c: Vec<char> = src.chars().collect();
    let n = c.len();
    let mut i = 0;
    while i < n {
        match c[i] {
            '/' if c.get(i + 1) == Some(&'/') => {
                while i < n && c[i] != '\n' {
                    i += 1;
                }
            }
            '/' if c.get(i + 1) == Some(&'*') => {
                let mut depth = 1usize;
                i += 2;
                while i < n && depth > 0 {
                    if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                        depth += 1;
                        i += 2;
                    } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                if depth > 0 {
                    return None;
                }
            }
            '"' => i = skip_string(&c, i + 1)?,
            '\'' => i = skip_quote(&c, i, false)?,
            ch if ch.is_alphabetic() || ch == '_' => {
                let start = i;
                while i < n && (c[i].is_alphanumeric() || c[i] == '_') {
                    i += 1;
                }
                let word: String = c[start..i].iter().collect();
                match (word.as_str(), c.get(i)) {
                    ("b", Some('\'')) => {
                        i = skip_quote(&c, i, true)?;
                        continue;
                    }
                    ("b" | "c", Some('"')) => {
                        i = skip_string(&c, i + 1)?;
                        continue;
                    }
                    ("r" | "br" | "cr", Some('#' | '"')) => {
                        let mut hashes = 0;
                        let mut j = i;
                        while c.get(j) == Some(&'#') {
                            hashes += 1;
                            j += 1;
                        }
                        if c.get(j) == Some(&'"') {
                            i = skip_raw_string(&c, j + 1, hashes)?;
                            continue;
                        }
                    }
                    _ => {}
                }
                if word == "unsafe" {
                    return Some(true);
                }
            }
            _ => i += 1,
        }
    }
    Some(false)
}

/// Skip a `'` at `c[i]`: a char/byte literal or, when `byte` is false, a
/// lifetime/label.  Returns the index after it, or `None` when malformed.
fn skip_quote(c: &[char], i: usize, byte: bool) -> Option<usize> {
    let after = i + 1;
    let end = match c.get(after)? {
        '\\' => skip_escape(c, after + 1)?,
        '\'' | '\n' | '\r' => return None,
        _ => after + 1,
    };
    if c.get(end) == Some(&'\'') {
        return Some(end + 1);
    }
    // Not a literal: a lifetime or label, which is an identifier right after
    // the quote.  A byte literal can never be one.
    let first = *c.get(after)?;
    if byte || !(first.is_alphabetic() || first == '_') {
        return None;
    }
    let mut j = after;
    while j < c.len() && (c[j].is_alphanumeric() || c[j] == '_') {
        j += 1;
    }
    Some(j)
}

/// Skip the escape body after a backslash at `c[i - 1]`; returns the index
/// after it, or `None` for an unknown or malformed escape.
fn skip_escape(c: &[char], i: usize) -> Option<usize> {
    match c.get(i)? {
        '\'' | '"' | '\\' | 'n' | 'r' | 't' | '0' => Some(i + 1),
        'x' => (c.get(i + 1)?.is_ascii_hexdigit() && c.get(i + 2)?.is_ascii_hexdigit())
            .then_some(i + 3),
        'u' => {
            if c.get(i + 1) != Some(&'{') {
                return None;
            }
            let mut j = i + 2;
            let digits_start = j;
            while c.get(j)?.is_ascii_hexdigit() || c[j] == '_' {
                j += 1;
            }
            (j > digits_start && c[j] == '}').then_some(j + 1)
        }
        _ => None,
    }
}

/// Skip a string body (the opening quote is already consumed).
fn skip_string(c: &[char], mut i: usize) -> Option<usize> {
    while i < c.len() {
        match c[i] {
            '\\' => i += 2,
            '"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

fn skip_raw_string(c: &[char], mut i: usize, hashes: usize) -> Option<usize> {
    while i < c.len() {
        if c[i] == '"' && (0..hashes).all(|k| c.get(i + 1 + k) == Some(&'#')) {
            return Some(i + 1 + hashes);
        }
        i += 1;
    }
    None
}

/// Every `src/**/*.rs` file (symlinks are not followed) whose code contains
/// `unsafe`, as paths relative to `src`, sorted.
pub fn scan_unsafe_sources(package_dir: &Path) -> Result<Vec<String>, EvidenceError> {
    fn walk(
        dir: &Path,
        rel: &str,
        depth: usize,
        out: &mut Vec<String>,
    ) -> Result<(), EvidenceError> {
        if depth > 32 {
            return err("src tree is nested too deeply");
        }
        let entries = std::fs::read_dir(dir)
            .map_err(|e| EvidenceError(format!("cannot read {}: {e}", dir.display())))?;
        let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            let rel_name = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let ty = entry
                .file_type()
                .map_err(|e| EvidenceError(format!("cannot stat {}: {e}", path.display())))?;
            if ty.is_dir() {
                walk(&path, &rel_name, depth + 1, out)?;
            } else if ty.is_file() && name.ends_with(".rs") {
                let bytes = read_capped(&path, MAX_MANIFEST_BYTES)?;
                if has_unsafe_token(&String::from_utf8_lossy(&bytes)) {
                    out.push(rel_name);
                }
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(&package_dir.join("src"), "", 0, &mut out)?;
    Ok(out)
}

/// A manifest-supplied spec path must stay inside the repository: relative,
/// made only of normal components (no `..`, no root or drive prefix).
fn check_spec_path(relative: &str) -> Result<(), EvidenceError> {
    use std::path::Component;
    if relative.is_empty() || relative.contains('\\') {
        return err(format!(
            "spec path {relative:?} is empty or contains a backslash"
        ));
    }
    let p = Path::new(relative);
    if p.is_absolute() || !p.components().all(|c| matches!(c, Component::Normal(_))) {
        return err(format!(
            "spec path {relative:?} must be relative with no `..` components"
        ));
    }
    Ok(())
}

/// Locate the Warrant document named by a manifest by walking up from the
/// package directory (the manifest stores a repository-relative path).
fn find_spec(package_dir: &Path, relative: &str) -> Result<PathBuf, EvidenceError> {
    check_spec_path(relative)?;
    let start = package_dir
        .canonicalize()
        .map_err(|e| EvidenceError(format!("package dir {}: {e}", package_dir.display())))?;
    for dir in start.ancestors() {
        let candidate = dir.join(relative);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    err(format!(
        "spec {relative} not found above {}",
        package_dir.display()
    ))
}

/// The directory name of a package, which names both of its legal Warrant
/// documents.
fn package_name(package_dir: &Path) -> Result<String, EvidenceError> {
    let canon = package_dir
        .canonicalize()
        .map_err(|e| EvidenceError(format!("package dir {}: {e}", package_dir.display())))?;
    let name = canon
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| EvidenceError("package dir has no name".into()))?;
    Ok(name.to_string())
}

/// Check the Warrant document a manifest names.  Pinning the path to the
/// package name stops a manifest from naming some other package's document;
/// pinning it to the reviewed `evidence.bindings` stops it from choosing between
/// the package's own two.
///
/// ```text
/// evidence.bindings      the manifest may name
/// ---------------------  ------------------------------------------
/// present                exactly its `spec` line, itself one of
///                        code/specs/<p>.warrant
///                        code/specs/contracts/<p>/<p>.warrant
/// absent                 code/specs/<p>.warrant only
/// ```
///
/// A contract is only reachable through bindings: without them nothing reviewed
/// says the contract, rather than the top-level file, is the package's document.
fn check_manifest_spec(
    who: &str,
    package: &str,
    named: &str,
    bound: Option<&str>,
) -> Result<(), EvidenceError> {
    let want = match bound {
        Some(spec) => spec.to_string(),
        None => format!("code/specs/{package}.warrant"),
    };
    if named != want || !is_package_spec_path(package, named) {
        return err(format!(
            "{who} manifest names spec {named:?}, expected {want:?}"
        ));
    }
    Ok(())
}

/// A `not-live` proof entry is an acknowledged absence of proof, and it makes
/// the report *weaker* (no proof block, an unapproved exemption), so a manifest
/// must not be able to reach it by itself.  Each such entry must carry no
/// certificate, the label `not-live` and a non-empty blocker note, and its
/// operation must be declared `proofs_not_live=<reason>` in the package's
/// reviewed `evidence.bindings`.  Without that declaration the entry is
/// rejected, so dropping a proof to `not-live` is a visible change to a second
/// file, not a one-line edit to a generated manifest.
fn check_not_live_entries(package_dir: &Path, proofs: &[ProofEntry]) -> Result<(), EvidenceError> {
    let not_live: Vec<&ProofEntry> = proofs.iter().filter(|p| p.verdict == "not-live").collect();
    if not_live.is_empty() {
        return Ok(());
    }
    let path = package_dir.join("evidence.bindings");
    let declared = if path.is_file() {
        let bytes = read_capped(&path, MAX_MANIFEST_BYTES)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| EvidenceError(format!("{} is not UTF-8", path.display())))?;
        parse_evidence_bindings(&text)
            .map_err(|e| EvidenceError(format!("{}: {e}", path.display())))?
            .proofs_not_live
    } else {
        BTreeMap::new()
    };
    for p in not_live {
        if !p.certificates.is_empty() {
            return err(format!(
                "{}: a `not-live` entry cannot cite certificates",
                p.id
            ));
        }
        if p.label != "not-live" {
            return err(format!(
                "{}: a `not-live` entry must carry the label `not-live`, not {:?}",
                p.id, p.label
            ));
        }
        if p.note.trim().is_empty() {
            return err(format!(
                "{}: a `not-live` entry must record the blocker in `note`",
                p.id
            ));
        }
        if !declared.contains_key(&p.op) {
            return err(format!(
                "{}: recorded `not-live` but operation `{}` is not declared `proofs_not_live=<reason>` in {}",
                p.id,
                p.op,
                path.display()
            ));
        }
    }
    Ok(())
}

/// Validate the VER-P047 refusal-only source anchor against the current source,
/// spec and reviewed bindings. This proof kind is a report claim fallback only;
/// it is deliberately excluded from cost and weakness calculations below.
struct SourceProofSnapshot<'a> {
    frame: &'a [u8],
    cargo_manifest: &'a [u8],
    proof_spec_sha256: &'a str,
    proof_source_sha256: &'a str,
    current_source_sha256: &'a str,
}

fn check_source_equivalence_entries(
    package_dir: &Path,
    spec: &SpecFacts,
    proofs: &[ProofEntry],
    snapshot: &SourceProofSnapshot<'_>,
) -> Result<(), EvidenceError> {
    let entries: Vec<&ProofEntry> = proofs
        .iter()
        .filter(|p| p.kind == "source-equivalence")
        .collect();
    if entries.is_empty() {
        return Ok(());
    }
    if snapshot.proof_spec_sha256 != spec.sha256 {
        return err("source-equivalence fallback is bound to a stale Warrant spec");
    }
    if snapshot.proof_source_sha256 != snapshot.current_source_sha256 {
        return err("source-equivalence fallback is bound to a stale Rust source tree");
    }

    let binding_path = package_dir.join("evidence.bindings");
    let binding_bytes = read_capped(&binding_path, MAX_MANIFEST_BYTES)?;
    let binding_text = std::str::from_utf8(&binding_bytes)
        .map_err(|_| EvidenceError(format!("{} is not UTF-8", binding_path.display())))?;
    let bindings = parse_evidence_bindings(binding_text)
        .map_err(|e| EvidenceError(format!("{}: {e}", binding_path.display())))?;

    let mut seen_ops = BTreeSet::new();
    for entry in entries {
        let op = spec
            .ops
            .iter()
            .find(|op| op.name == entry.op)
            .ok_or_else(|| {
                EvidenceError(format!(
                    "{} names unknown Warrant operation `{}`",
                    entry.id, entry.op
                ))
            })?;
        if !seen_ops.insert(op.name.as_str()) {
            return err(format!(
                "operation `{}` has duplicate source-equivalence fallback entries",
                op.name
            ));
        }
        let want_id = format!("warrant/{}/source-equivalence/{}", spec.module, op.name);
        if entry.id != want_id {
            return err(format!(
                "{}: source-equivalence fallback id must be `{want_id}`",
                entry.id
            ));
        }
        if entry.label != "not-live" || entry.verdict != "not-live" {
            return err(format!(
                "{}: source-equivalence fallback must be not-live",
                entry.id
            ));
        }
        if entry.max_len != 0
            || !entry.certificates.is_empty()
            || !entry.obligation_sha256.is_empty()
        {
            return err(format!(
                "{}: refusal-only source-equivalence entry cannot carry bounds or proof material",
                entry.id
            ));
        }
        if !op.labelled_public || op.has_secret || op.has_steps_bound {
            return err(format!(
                "{}: fallback requires every parameter explicitly public, no secret labels and no steps bound",
                entry.id
            ));
        }
        if proofs
            .iter()
            .any(|p| p.op == op.name && (p.kind == "constant-time" || p.kind == "steps-bound"))
        {
            return err(format!(
                "{}: source-equivalence fallback cannot replace or accompany a cost-proof anchor",
                entry.id
            ));
        }
        let binding = bindings
            .manifest
            .bindings
            .get(op.name.as_str())
            .ok_or_else(|| {
                EvidenceError(format!("{}: operation has no evidence binding", entry.id))
            })?;
        // WX-F slice 1: driver records have no single export to compare
        // against. Refuse loudly instead of treating them as matching.
        let export = binding.export.as_deref().ok_or_else(|| {
            EvidenceError(format!(
                "{}: operation uses a WX-F driver; source-equivalence checks land in a later slice",
                entry.id
            ))
        })?;
        if entry.function != export {
            return err(format!(
                "{}: source-equivalence function `{}` does not match bound export `{export}`",
                entry.id, entry.function
            ));
        }
        if !bindings.proofs_not_live.contains_key(&op.name) {
            return err(format!(
                "{}: operation lacks a reviewed proofs_not_live opt-in",
                entry.id
            ));
        }
        let refusal = crate::source_equivalence::reproduce_refusal(
            snapshot.frame,
            snapshot.cargo_manifest,
            export,
        )?;
        let want_note_prefix = format!("isolated export attempt: {refusal};");
        if !entry.note.starts_with(&want_note_prefix) {
            return err(format!(
                "{}: source-equivalence note does not record the reproduced frontend refusal",
                entry.id
            ));
        }
    }
    Ok(())
}

/// Record `id`, failing when it was already seen or collides with an
/// attestation id.
fn claim_id(seen: &mut BTreeSet<String>, id: &str, what: &str) -> Result<(), EvidenceError> {
    if id.is_empty() {
        return err(format!("{what} entry has an empty id"));
    }
    if ATTESTATION_IDS.contains(&id)
        || id.starts_with(UNVERIFIED_PREFIX)
        || id.starts_with("runtime-memory-safety::")
    {
        return err(format!(
            "{what} id `{id}` collides with a reserved attestation id"
        ));
    }
    if !seen.insert(id.to_string()) {
        return err(format!("duplicate evidence id `{id}` ({what})"));
    }
    Ok(())
}

impl Evidence {
    /// The source-derived mixed-profile telemetry in report order. A `None`
    /// result deliberately preserves the legacy report shape for documents
    /// that use only WX-G or only WX-H.
    pub fn operation_observations_for_report(&self) -> Option<Vec<OperationObservation>> {
        if !mixed_observation_profile(&self.spec) {
            return None;
        }
        let mut observations: Vec<OperationObservation> = self
            .tests
            .iter()
            .filter_map(|test| test.operation_observations.as_ref())
            .flat_map(|rows| rows.iter().cloned())
            .collect();
        observations.sort_by(|a, b| a.test_id.cmp(&b.test_id));
        Some(observations)
    }

    /// The source-owned by-value observations flattened in report order.
    /// Roleless manifests retain the prior report shape.
    pub fn state_role_observations_for_report(&self) -> Option<Vec<StateRoleObservation>> {
        self.spec.state_roles.as_ref()?;
        let mut observations: Vec<StateRoleObservation> = self
            .state_role_test_observations
            .values()
            .filter_map(Option::as_ref)
            .flat_map(|rows| rows.iter().cloned())
            .collect();
        observations.sort_by(|left, right| left.test_id.cmp(&right.test_id));
        Some(observations)
    }

    /// Source-derived, report-facing status per role in Warrant declaration order.
    pub fn state_role_summaries_for_report(&self) -> Option<Vec<crate::report::StateRoleSummary>> {
        let plan = self.spec.state_roles.as_ref()?;
        let observations = self.state_role_test_observations_for_roles();
        Some(
            plan.roles
                .iter()
                .map(|role| {
                    derive_state_role_summary(role, &self.tests, &observations, &self.spec.module)
                })
                .collect(),
        )
    }

    fn state_role_test_observations_for_roles(
        &self,
    ) -> BTreeMap<String, Vec<StateRoleObservation>> {
        self.state_role_test_observations
            .iter()
            .filter_map(|(id, rows)| rows.as_ref().map(|rows| (id.clone(), rows.clone())))
            .collect()
    }

    /// The exact source context that gives meaning to role records.
    pub fn state_role_context_for_report(&self) -> Option<crate::report::StateRoleContext> {
        let plan = self.spec.state_roles.as_ref()?;
        Some(crate::report::StateRoleContext {
            spec_sha256: plan.spec_sha256.clone(),
            source_sha256: self.source_sha256.clone(),
            bindings_sha256: plan.bindings_sha256.clone(),
        })
    }

    /// Load every manifest under `<package_dir>/evidence`.
    pub fn load(package_dir: &Path) -> Result<Evidence, EvidenceError> {
        let dir = package_dir.join("evidence");
        let mut seen: BTreeSet<String> = BTreeSet::new();

        let mut manifest_sha256 = BTreeMap::new();
        let mut pinned = BTreeMap::new();
        let tpath = dir.join("test-manifest.json");
        let (tv, tdigest) = parse_with_digest(&tpath)?;
        manifest_sha256.insert("test".to_string(), tdigest);
        schema(&tv, "warrant-test-evidence-v1", &tpath)?;
        let state_role_bindings_sha256 =
            opt_sha256(&tv, "state_role_bindings_sha256", "test manifest")?;
        let parsed_tests = parse_test_entries(&tv, &mut seen, &mut pinned)?;
        let tests = parsed_tests.tests;
        let state_role_test_observations = parsed_tests.state_role_observations;
        let spec_rel = req_text(&tv, "spec", "test manifest")?;

        // The proof manifest is required: every package's Warrant document
        // declares `labels` and `bound` rows, so there is always at least one
        // obligation to account for, as a verdict or as a `not-live` entry.
        let ppath = dir.join("proof-manifest.json");
        let (pv, pdigest) = parse_with_digest(&ppath)?;
        manifest_sha256.insert("proof".to_string(), pdigest);
        schema(&pv, "warrant-proof-evidence-v1", &ppath)?;
        let mut proofs = Vec::new();
        for p in pv
            .get("proofs")
            .and_then(|x| x.as_array())
            .ok_or_else(|| EvidenceError("proof manifest has no proofs".into()))?
        {
            let what = "proof manifest";
            let id = req_text(p, "id", what)?;
            claim_id(&mut seen, &id, what)?;
            record_pinned(p, &id, &mut pinned)?;
            let kind = req_text(p, "kind", what)?;
            if kind == "source-equivalence" {
                let allowed = [
                    "id",
                    "op",
                    "function",
                    "kind",
                    "label",
                    "verdict",
                    "max_len",
                    "certificates",
                    "note",
                ];
                let object = p.as_object().ok_or_else(|| {
                    EvidenceError(format!("{id}: source-equivalence entry must be an object"))
                })?;
                if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
                    return err(format!("{id}: unknown source-equivalence field `{key}`"));
                }
                if p.get("max_len").is_none() || num(p, "max_len")? != 0 {
                    return err(format!("{id}: source-equivalence max_len must be zero"));
                }
                if !matches!(p.get("certificates").and_then(|v| v.as_array()), Some(certs) if certs.is_empty())
                {
                    return err(format!(
                        "{id}: source-equivalence certificates must be an empty array"
                    ));
                }
            }
            let mut certificates = Vec::new();
            for c in p
                .get("certificates")
                .and_then(|x| x.as_array())
                .unwrap_or(&[])
            {
                let kind = req_text(c, "kind", what)?;
                if kind != TRIVIAL_CERT_KIND && kind != "miter" {
                    return err(format!("{id}: unknown certificate kind `{kind}`"));
                }
                certificates.push(CertRef {
                    id: req_text(c, "id", what)?,
                    kind,
                });
            }
            proofs.push(ProofEntry {
                id,
                op: text(p, "op"),
                function: text(p, "function"),
                kind,
                label: text(p, "label"),
                verdict: req_text(p, "verdict", what)?,
                max_len: num(p, "max_len")?,
                certificates,
                obligation_sha256: text(p, "obligation_sha256"),
                note: text(p, "note"),
            });
        }

        // Benchmarks are optional the same way: no manifest, no benchmark
        // evidence (and the matrix then cannot cite any).
        let bpath = dir.join("bench-manifest.json");
        let bv = if bpath.is_file() {
            let (bv, bdigest) = parse_with_digest(&bpath)?;
            manifest_sha256.insert("bench".to_string(), bdigest);
            schema(&bv, "warrant-bench-evidence-v1", &bpath)?;
            Some(bv)
        } else {
            None
        };
        let mut bench = Vec::new();
        for t in bv
            .as_ref()
            .and_then(|b| b.get("tests"))
            .and_then(|x| x.as_array())
            .unwrap_or(&[])
        {
            let what = "bench manifest";
            let id = req_text(t, "id", what)?;
            claim_id(&mut seen, &id, what)?;
            record_pinned(t, &id, &mut pinned)?;
            bench.push((id, req_text(t, "verdict", what)?));
        }

        // The Warrant document is the package's own, named identically by every
        // manifest, and every manifest describes the same module.
        let package = package_name(package_dir)?;
        let binding_path = package_dir.join("evidence.bindings");
        let binding_bytes = if binding_path.is_file() {
            Some(read_capped(&binding_path, MAX_MANIFEST_BYTES)?)
        } else {
            None
        };
        let bound_spec = binding_bytes
            .as_deref()
            .map(|bytes| {
                let text = std::str::from_utf8(bytes)
                    .map_err(|_| EvidenceError("evidence.bindings is not UTF-8".into()))?;
                parse_evidence_bindings(text)
                    .map(|bindings| bindings.spec)
                    .map_err(|e| EvidenceError(format!("evidence.bindings: {e}")))
            })
            .transpose()?;
        let proof_spec = req_text(&pv, "spec", "proof manifest")?;
        for (who, got) in [("test", &spec_rel), ("proof", &proof_spec)] {
            check_manifest_spec(who, &package, got, bound_spec.as_deref())?;
        }
        let want_spec = spec_rel.clone();
        let spec_path = find_spec(package_dir, &want_spec)?;
        let spec = load_spec(&spec_path, binding_bytes.as_deref())?;
        let derived_bindings_sha256 = spec
            .state_roles
            .as_ref()
            .map(|plan| plan.bindings_sha256.as_str());
        if state_role_bindings_sha256.as_deref() != derived_bindings_sha256 {
            return err("state_role_bindings_sha256 does not match the checked role bindings");
        }
        check_mixed_observations(&spec, &tests)?;
        check_state_role_observations(
            &spec,
            &tests,
            &state_role_test_observations,
            mixed_observation_profile(&spec),
        )?;
        validate_parent_verdict_consistency(
            &spec,
            spec.state_roles.as_ref(),
            &tests,
            &state_role_test_observations,
        )?;
        for (who, v) in [
            ("test", Some(&tv)),
            ("proof", Some(&pv)),
            ("bench", bv.as_ref()),
        ] {
            let Some(v) = v else { continue };
            let module = req_text(v, "module", &format!("{who} manifest"))?;
            if module != spec.module {
                return err(format!(
                    "{who} manifest is for module {module:?} but the spec defines {:?}",
                    spec.module
                ));
            }
        }

        check_not_live_entries(package_dir, &proofs)?;

        let cert = load_cert(&package_dir.join("effect_certificate.json"))?;
        // The binding covers every `src/**/*.rs` (audit N2), with the framing
        // the producers share via `test_bootstrap::manifest::frame_sources`.
        let source_framed = coding_adventures_test_bootstrap::manifest::source_tree_framing(
            &package_dir.join("src"),
        )
        .map_err(|e| {
            EvidenceError(format!(
                "cannot bind evidence to {}/src: {e}",
                package_dir.display()
            ))
        })?;
        let current_source_sha256 = sha256_hex(&source_framed);
        let cargo_manifest = if proofs
            .iter()
            .any(|proof| proof.kind == "source-equivalence")
        {
            let cargo_path = package_dir.join("Cargo.toml");
            read_capped(&cargo_path, MAX_MANIFEST_BYTES)?
        } else {
            Vec::new()
        };
        check_source_equivalence_entries(
            package_dir,
            &spec,
            &proofs,
            &SourceProofSnapshot {
                frame: &source_framed,
                cargo_manifest: &cargo_manifest,
                proof_spec_sha256: &text(&pv, "spec_sha256"),
                proof_source_sha256: &text(&pv, "source_sha256"),
                current_source_sha256: &current_source_sha256,
            },
        )?;
        let unsafe_source_files = scan_unsafe_sources(package_dir)?;
        if !unsafe_source_files.is_empty() && cert.unsafe_exceptions.is_empty() {
            return err(format!(
                "source contains `unsafe` ({}) but the effect certificate declares no unsafe exception",
                unsafe_source_files.join(", ")
            ));
        }

        // The assumption catalogue comes from the same repository root as the
        // Warrant document (`<root>/<want_spec>`), and that root
        // must lie strictly above the package: a package cannot ship its own
        // catalogue (or spec tree) and be checked against it.
        let spec_root = spec_path
            .ancestors()
            .nth(want_spec.split('/').count())
            .ok_or_else(|| {
                EvidenceError(format!(
                    "spec {} has no repository root",
                    spec_path.display()
                ))
            })?;
        let catalogue = CatalogueSet::load_for_package(spec_root, package_dir)
            .map_err(|e| EvidenceError(e.to_string()))?;
        let package_id = format!("rust/{package}");

        // The lane rungs come from the registry above the package and the lane
        // loader, never from this package's own manifests (VER04i 8.3).  An
        // `active` lane that does not load fails the whole load.
        let lanes = crate::lane_report::derive_lane_rungs(spec_root, &package_id)
            .map_err(|e| EvidenceError(format!("lane evidence: {e}")))?;

        // The audit profile is the package's own file; a missing or malformed
        // one fails the load, so no report is ever produced under a guessed
        // profile.
        let profile = AuditProfile::load(package_dir).map_err(|e| EvidenceError(e.to_string()))?;

        Ok(Evidence {
            tests,
            test_spec_sha256: text(&tv, "spec_sha256"),
            test_source_sha256: text(&tv, "source_sha256"),
            // An absent (optional) bench manifest has no source binding to go
            // stale; a present one must match, exactly as before.
            bench_source_sha256: match bv.as_ref() {
                Some(b) => text(b, "source_sha256"),
                None => sha256_hex(&source_framed),
            },
            unsafe_source_files,
            proofs,
            proof_spec_sha256: text(&pv, "spec_sha256"),
            proof_source_sha256: text(&pv, "source_sha256"),
            bench,
            hw_instruction_counters: bv
                .as_ref()
                .map(|b| text(b, "hw_instruction_counters"))
                .unwrap_or_else(|| "not-live".to_string()),
            spec,
            cert,
            source_sha256: current_source_sha256,
            state_role_bindings_sha256,
            state_role_test_observations,
            profile,
            proofs_dir: dir.join("proofs"),
            package_id,
            catalogue,
            lanes,
            manifest_sha256,
            pinned,
        })
    }

    /// Which manifest holds evidence id `id`, and the verdict it records.
    pub fn manifest_entry(&self, id: &str) -> Option<(&'static str, &str)> {
        if let Some(t) = self.tests.iter().find(|t| t.id == id) {
            return Some(("test", t.verdict.as_str()));
        }
        if let Some(p) = self.proofs.iter().find(|p| p.id == id) {
            return Some(("proof", p.verdict.as_str()));
        }
        self.bench
            .iter()
            .find(|(b, _)| b == id)
            .map(|(_, v)| ("bench", v.as_str()))
    }

    /// Every id a report may cite, with the verdict it carries.
    pub fn known_ids(&self) -> BTreeMap<String, String> {
        let mut ids = BTreeMap::new();
        for t in &self.tests {
            if t.kind != "lemma" {
                ids.insert(t.id.clone(), t.verdict.clone());
            }
        }
        for p in &self.proofs {
            ids.insert(p.id.clone(), p.verdict.clone());
        }
        for (id, verdict) in &self.bench {
            ids.insert(id.clone(), verdict.clone());
        }
        for id in self.attestation_ids() {
            ids.insert(id, "pass".into());
        }
        if self.cert.label == "proved" {
            for lang in [
                "rust",
                "typescript",
                "javascript",
                "python",
                "go",
                "java",
                "csharp",
                "swift",
                "c",
                "cpp",
            ] {
                ids.insert(format!("runtime-memory-safety::{lang}"), "pass".into());
            }
        }
        ids
    }

    /// Attestations that follow from the effect certificate.  Each exists only
    /// while the certificate supports it, so a claim of "no unsafe" disappears
    /// the moment an `unsafe_code` exception is declared.
    pub fn attestation_ids(&self) -> BTreeSet<String> {
        let mut ids = BTreeSet::new();
        let declared = &self.cert.declared_effects;
        let has = |prefix: &str| declared.iter().any(|d| d.starts_with(prefix));
        if self.cert.label == "proved" {
            ids.insert("effect-certificate::proved".to_string());
            ids.insert("analyzer::no-dynamic-eval".into());
            ids.insert("analyzer::no-prototype-pollution".into());
        }
        if self.cert.unsafe_exceptions.is_empty() && self.unsafe_source_files.is_empty() {
            ids.insert("analyzer::no-unsafe-or-ffi".into());
        } else {
            ids.insert("effect-certificate::unsafe-exception".into());
        }
        for (prefix, id) in [
            ("proc:", "capability-audit::proc-empty"),
            ("fs:", "capability-audit::fs-empty"),
            ("ui:", "capability-audit::ui-empty"),
            ("stdout:", "capability-audit::stdout-empty"),
            ("rand:", "capability-audit::rand-empty"),
            ("thread:", "capability-audit::thread-empty"),
        ] {
            if !has(prefix) {
                ids.insert(id.into());
            }
        }
        if !has("fs:") && !has("proc:") {
            ids.insert("capability-audit::no-external-resources".into());
        }
        if declared.is_empty() {
            ids.insert("capability-audit::no-database-sinks".into());
        }
        if self.cert.other_exceptions.is_empty() {
            ids.insert("capability-audit::banned-constructs-clean".into());
        }
        let has_ct_claims = self.spec.claims.iter().any(|(name, _)| {
            name.starts_with("ct_")
                || name.contains("constant-time")
                || name.contains("constant_time")
                || name.contains("secret")
        });
        let has_ct_proofs = self.proofs.iter().any(|p| p.kind == "constant-time");
        let has_secret_ops = self.spec.ops.iter().any(|o| o.has_secret);

        if self.spec_all_operands_public() && !has_secret_ops && !has_ct_proofs && !has_ct_claims {
            ids.insert("capability-audit::no-secret-inputs".into());
        }
        if self.spec_all_operands_public() {
            ids.insert(NO_SECRET_OPERANDS_ATTESTATION.into());
        }
        ids
    }

    /// Does the Warrant document declare at least one operation and label
    /// every operand of every operation `public`?  (Read from the spec on disk,
    /// so a report cannot assert it.)
    pub fn spec_all_operands_public(&self) -> bool {
        !self.spec.ops.is_empty() && self.spec.ops.iter().all(|o| o.labelled_public)
    }

    /// The CWE-409 facts: which operations are bounded by an `output` row and
    /// whether the test manifest holds the passing evidence for each.
    ///
    /// For every operation with an `output` row the manifest must hold, for
    /// each of exhaustive, property and fuzz, a passing `<op>/output-bound`
    /// entry; the operation must also declare a `heap` row; and every observed
    /// entry of the operation must have measured a peak within its bound.
    /// Each such suite must also have run at least one case (`cases + iterations >= 1`)
    /// and each `output-bound` entry must carry both `max_observed_heap` and
    /// `bound_at_max`: a missing field is refused by name, never skipped.
    /// Anything less is listed in [`DecompressionBounds::unproven`], which keeps
    /// the weakness row open: an absent fact is never read as a pass.
    pub fn decompression_bounds(&self) -> DecompressionBounds {
        let mut b = DecompressionBounds::default();
        for op in self.spec.ops.iter().filter(|o| o.has_output_bound) {
            b.ops.push(op.name.clone());
            if !op.has_heap_bound {
                b.unproven.push(format!(
                    "{}: no `heap` bound row beside the `output` row",
                    op.name
                ));
            }
            let claim = format!("{}/output-bound", op.name);
            for kind in OUTPUT_BOUND_SUITE_KINDS {
                let found: Vec<&TestEntry> = self
                    .tests
                    .iter()
                    .filter(|t| t.kind == kind && t.op == op.name && t.claim == claim)
                    .collect();
                match found.as_slice() {
                    [] => b
                        .unproven
                        .push(format!("{}: no {kind} suite for {claim}", op.name)),
                    entries => {
                        for t in entries {
                            // A suite that ran nothing proves nothing (CWE-409 review
                            // finding 2): `cases` counts exhaustive and property inputs,
                            // `iterations` the fuzz executions, so one of them must be >= 1.
                            if t.cases.saturating_add(t.iterations) == 0 {
                                b.unproven.push(format!(
                                    "{}: {} ran no cases (cases = 0, iterations = 0)",
                                    op.name, t.id
                                ));
                            }
                            // Every output-bound entry is *measured against* the heap row, so
                            // it must carry both numbers.  The loop below skips an entry
                            // that lacks either; for these entries that skip would turn "not
                            // observed" into "not a failure", so refuse it by name instead.
                            for (field, present) in [
                                ("max_observed_heap", t.max_observed_heap.is_some()),
                                ("bound_at_max", t.bound_at_max.is_some()),
                            ] {
                                if !present {
                                    b.unproven.push(format!(
                                        "{}: {} is missing `{field}`",
                                        op.name, t.id
                                    ));
                                }
                            }
                            if t.verdict != "pass" {
                                b.unproven
                                    .push(format!("{}: {} is {}", op.name, t.id, t.verdict));
                            } else {
                                b.ids.push(t.id.clone());
                                b.cases =
                                    b.cases.saturating_add(t.cases).saturating_add(t.iterations);
                            }
                        }
                    }
                }
            }
            // Heap: every observed entry of this operation, not only the
            // output-bound suites, stayed within its bound.
            let mut observed = 0u64;
            for t in self.tests.iter().filter(|t| t.op == op.name) {
                let (Some(peak), Some(bound)) = (t.max_observed_heap, t.bound_at_max) else {
                    continue;
                };
                observed += 1;
                if peak > bound {
                    b.unproven.push(format!(
                        "{}: {} peaked at {peak} bytes over its {bound}-byte bound",
                        op.name, t.id
                    ));
                }
                if peak > b.max_observed_heap {
                    b.max_observed_heap = peak;
                    b.bound_at_max = bound;
                }
            }
            if op.has_heap_bound && observed == 0 {
                b.unproven.push(format!(
                    "{}: no entry was observed against the `heap` row",
                    op.name
                ));
            }
        }
        b.ids.sort();
        b
    }

    fn entries<'a>(&'a self, kind: &'a str, op: &'a str) -> impl Iterator<Item = &'a TestEntry> {
        self.tests
            .iter()
            .filter(move |t| t.kind == kind && t.op == op)
    }

    fn all_pass_nonempty<'a>(entries: impl Iterator<Item = &'a TestEntry>) -> bool {
        let v: Vec<_> = entries.collect();
        !v.is_empty() && v.iter().all(|t| t.verdict == "pass")
    }

    fn proof_obligations<'a>(&'a self, op: &'a str) -> impl Iterator<Item = &'a ProofEntry> {
        self.proofs.iter().filter(move |p| {
            p.op == op
                && (p.kind == "constant-time"
                    || p.kind == "steps-bound"
                    || p.kind == "source-equivalence")
        })
    }

    /// Package facts for the weakness matrix, every one read from a manifest.
    pub fn audit_context(&self, package_id: &str) -> PackageAuditContext {
        // Every constant-time and steps-bound obligation is considered, live or
        // not (as on main before the generalisation): a `not-live` or
        // `unchecked` entry is an operation with no proof, and it must block a
        // discharge that the other operations' passing proofs would otherwise
        // support.  Only a proven entry (verdict `pass`, ranked label) is ever
        // *cited* as evidence.
        let ct: Vec<&ProofEntry> = self
            .proofs
            .iter()
            .filter(|p| p.kind == "constant-time")
            .collect();
        let steps: Vec<&ProofEntry> = self
            .proofs
            .iter()
            .filter(|p| p.kind == "steps-bound")
            .collect();
        let proven = |p: &ProofEntry| p.verdict == "pass" && label_rank(&p.label).is_some();
        let ids_of = |v: &[&ProofEntry], keep: &dyn Fn(&ProofEntry) -> bool| -> Vec<String> {
            v.iter().filter(|p| keep(p)).map(|p| p.id.clone()).collect()
        };
        let (ct_unproven, steps_unproven) = (
            ids_of(&ct, &|p| !proven(p)),
            ids_of(&steps, &|p| !proven(p)),
        );
        let not_live = |kind: &str| -> Vec<&ProofEntry> {
            self.proofs
                .iter()
                .filter(|p| p.kind == kind && p.verdict == "not-live")
                .collect()
        };
        let (ct_nl, steps_nl) = (not_live("constant-time"), not_live("steps-bound"));
        let mut notes: Vec<&str> = ct_nl
            .iter()
            .chain(steps_nl.iter())
            .map(|p| p.note.as_str())
            .collect();
        notes.sort_unstable();
        notes.dedup();
        let proof_ok = |v: &[&ProofEntry]| !v.is_empty() && v.iter().all(|p| proven(p));
        let bench_ct: Vec<&(String, String)> = self
            .bench
            .iter()
            .filter(|(id, _)| id.starts_with("bench/ct_"))
            .collect();
        let bench_ok = !bench_ct.is_empty() && bench_ct.iter().all(|(_, v)| v == "pass");
        let weakest = |v: &[&ProofEntry]| {
            v.iter()
                .map(|p| p.label.clone())
                .min_by_key(|l| label_rank(l).unwrap_or(0))
                .unwrap_or_default()
        };
        let evidence = AuditEvidence {
            unsafe_exceptions: self.cert.unsafe_exceptions.clone(),
            step_bound_ids: ids_of(&steps, &proven),
            step_bound_label: weakest(&steps),
            alloc_ids: bench_ct.iter().map(|(id, _)| id.clone()).collect(),
            ct_proof_ids: ids_of(&ct, &proven),
            ct_proof_label: weakest(&ct),
            bench_ids: bench_ct.iter().map(|(id, _)| id.clone()).collect(),
            hw_counters: self.hw_instruction_counters.clone(),
            // Bounds-checking is claimed for the lowered code only when every
            // obligation ran; one unproven operation leaves the row open.
            oob_ids: if ct_unproven.is_empty() && steps_unproven.is_empty() {
                ct.iter()
                    .chain(steps.iter())
                    .map(|p| p.id.clone())
                    .collect()
            } else {
                Vec::new()
            },
            oob_label: weakest(&ct),
            ct_unproven,
            step_unproven: steps_unproven,
            missing_step_bound_ops: self
                .spec
                .ops
                .iter()
                .filter(|op| !op.has_steps_bound)
                .map(|op| op.name.clone())
                .collect(),
            warrant_operation_count: self.spec.ops.len(),
            ct_not_live: ct_nl.iter().map(|p| p.id.clone()).collect(),
            step_not_live: steps_nl.iter().map(|p| p.id.clone()).collect(),
            not_live_note: notes.join(" | "),
            no_secret_operand_ids: if self.spec_all_operands_public() {
                vec![NO_SECRET_OPERANDS_ATTESTATION.to_string()]
            } else {
                Vec::new()
            },
            profile: self.profile.clone(),
            all_ops_step_bounded: !self.spec.ops.is_empty()
                && self.spec.ops.iter().all(|o| o.has_steps_bound),
            decompression: self.decompression_bounds(),
        };
        let is_safe_rust = self.cert.label == "proved"
            && self.cert.unsafe_exceptions.is_empty()
            && self.unsafe_source_files.is_empty();
        let language_safety = if is_safe_rust {
            LanguageSafetyProfile::SafeRust
        } else {
            LanguageSafetyProfile::ManualMemoryChecked {
                language: "Rust (unsafe blocks)".to_string(),
            }
        };
        let has_secret_ops = self.spec.ops.iter().any(|o| o.has_secret);
        let constant_time_claims: Vec<String> = ct
            .iter()
            .map(|p| p.id.clone())
            .chain(
                self.spec
                    .claims
                    .iter()
                    .filter(|(name, _)| {
                        name.starts_with("ct_")
                            || name.contains("constant-time")
                            || name.contains("constant_time")
                            || name.contains("secret")
                    })
                    .map(|(name, _)| name.clone()),
            )
            .collect();
        PackageAuditContext {
            package_id: package_id.to_string(),
            language_safety,
            is_safe_rust,
            has_secret_ops,
            constant_time_claims,
            declared_capabilities: self.cert.declared_effects.clone(),
            has_wir_timing_proof: proof_ok(&ct),
            has_instruction_benchmarks: bench_ok,
            has_zero_alloc_proof: bench_ok,
            has_pbt_coverage: Self::all_pass_nonempty(
                self.tests.iter().filter(|t| t.kind == "property"),
            ),
            has_fuzz_coverage: Self::all_pass_nonempty(
                self.tests.iter().filter(|t| t.kind == "fuzz"),
            ),
            has_eval_analyzer_evidence: false,
            has_prototype_analyzer_evidence: false,
            evidence,
        }
    }

    /// Names of the operations the Warrant document states claims about: the
    /// ones whose exhaustive, property and fuzz evidence is *required*.
    fn claimed_ops(&self) -> BTreeSet<&str> {
        // Strength remains attached to the canonical primary attribution.
        // The complete applied-call set is retained for controls; per-call
        // attempt accounting belongs to the later D005b monitor contract.
        self.spec.claims.iter().map(|(_, op)| op.as_str()).collect()
    }

    /// Does every claimed operation have a non-empty, all-passing entry set of
    /// each of `kinds`?  Per operation, not pooled: one operation's passing
    /// suites must not paper over another operation with none.
    fn per_op_ok(&self, kinds: &[&str]) -> bool {
        let ops = self.claimed_ops();
        !ops.is_empty()
            && ops.iter().all(|op| {
                kinds
                    .iter()
                    .all(|k| Self::all_pass_nonempty(self.entries(k, op)))
            })
    }

    /// Does every operation of the document have at least one constant-time or
    /// steps-bound obligation, all of which passed with a ranked label?
    /// (`unknown`, `falsified`, `exceeded`, `unchecked` have no rank.)
    fn proofs_ok(&self) -> bool {
        !self.spec.ops.is_empty()
            && self.spec.ops.iter().all(|op| {
                let v: Vec<&ProofEntry> = self.proof_obligations(&op.name).collect();
                !v.is_empty()
                    && v.iter()
                        .all(|p| p.verdict == "pass" && label_rank(&p.label).is_some())
            })
    }

    /// Rung statuses computed from which kinds of evidence exist and pass.
    pub fn rungs(&self) -> RungsSummary {
        let status = |ok: bool| if ok { "pass" } else { "fail" }.to_string();
        let kind_ok = |k: &[&str]| {
            Self::all_pass_nonempty(self.tests.iter().filter(|t| k.contains(&t.kind.as_str())))
        };
        // E5 is `pass` only when every operation of the document has at
        // least one obligation and every obligation passed with a ranked label
        // (the hardened `proofs_ok`).  An obligation recorded `not-live`
        // (attempted, refused by the tooling, blocker in `note`) is an
        // acknowledged absence, so E5 reads `not-live` -- but only when every
        // *other* obligation is a ranked pass.  Anything else (a verdict that
        // is not `pass`, `unchecked`, an unranked label, an operation with no
        // obligation at all) is `fail`: never weaker than `proofs_ok`.
        let e5 = {
            let ok_or_not_live = |p: &ProofEntry| {
                p.verdict == "not-live" || (p.verdict == "pass" && label_rank(&p.label).is_some())
            };
            let covered = !self.spec.ops.is_empty()
                && self
                    .spec
                    .ops
                    .iter()
                    .all(|op| self.proof_obligations(&op.name).next().is_some());
            let all_fine = self
                .spec
                .ops
                .iter()
                .all(|op| self.proof_obligations(&op.name).all(ok_or_not_live));
            if !covered || !all_fine {
                "fail".to_string()
            } else if self.proofs_ok() {
                "pass".to_string()
            } else {
                "not-live".to_string()
            }
        };
        RungsSummary {
            e0: status(self.cert.label == "proved" && self.cert.declared_effects.is_empty()),
            e1: status(kind_ok(&["example"])),
            // No manifest of simulated-host or integration runs exists.
            e2: "not-live".into(),
            e3: status(self.per_op_ok(&["property", "exhaustive"])),
            e4: status(self.per_op_ok(&["fuzz"])),
            e5,
        }
    }
}

/// Order of proof labels: `proved` is strongest, `bounded(k)` ranks by `k`.
/// Anything else (`unknown`, `falsified`, `unchecked`) has no rank.
pub fn label_rank(label: &str) -> Option<u64> {
    if label == "proved" {
        return Some(u64::MAX);
    }
    label
        .strip_prefix("bounded(")
        .and_then(|r| r.strip_suffix(')'))
        .and_then(|k| k.parse::<u64>().ok())
}

// ---------------------------------------------------------------------------
// Claim derivation
// ---------------------------------------------------------------------------

fn status(ok: bool) -> String {
    if ok { "pass" } else { "fail" }.to_string()
}

/// Digest of the certificates backing `op`: SHA-256 over the sorted, unique
/// certificate ids, newline terminated.  Each id is itself the SHA-256 of the
/// certificate's `cnf ++ 0x00 ++ drat` bytes, which `verify_evidence`
/// recomputes from the files on disk.
pub fn certificate_digest(ev: &Evidence, op: &str) -> Option<String> {
    let ids: BTreeSet<&str> = ev
        .proof_obligations(op)
        .flat_map(|p| p.certificates.iter().map(|c| c.id.as_str()))
        .collect();
    if ids.is_empty() {
        return None;
    }
    let mut joined = String::new();
    for id in ids {
        joined.push_str(id);
        joined.push('\n');
    }
    Some(format!("drat:sha256:{}", sha256_hex(joined.as_bytes())))
}

/// How the certificates backing `op` should be described in the report:
/// [`TRIVIAL_MARK`] when any of them is a miter that collapsed to a constant
/// (valid, but the SAT solver and DRAT checker had nothing to do), else
/// [`MITER_MARK`].  The mark is derived, never typed in, and `--check` fails a
/// report that omits it.
pub fn certificate_kind(ev: &Evidence, op: &str) -> &'static str {
    let trivial = ev
        .proof_obligations(op)
        .flat_map(|p| p.certificates.iter())
        .any(|c| c.kind == TRIVIAL_CERT_KIND);
    if trivial {
        TRIVIAL_MARK
    } else {
        MITER_MARK
    }
}

/// Derive one claim per Warrant operation from the manifests.
pub fn derive_claims(ev: &Evidence) -> Result<Vec<ClaimEvidence>, EvidenceError> {
    let mut claims = Vec::new();
    for op in &ev.spec.ops {
        let obligations: Vec<&ProofEntry> = ev.proof_obligations(&op.name).collect();
        let Some(first) = obligations.first() else {
            return err(format!(
                "operation `{}` has no proof obligations in the manifest",
                op.name
            ));
        };
        let symbol = first.function.clone();
        // Checked: a hostile manifest must not wrap the totals (audit N3).
        let sum = |kind: &str, f: fn(&TestEntry) -> u64| -> Result<u64, EvidenceError> {
            ev.entries(kind, &op.name).try_fold(0u64, |acc, t| {
                acc.checked_add(f(t))
                    .filter(|total| *total <= MAX_COUNT)
                    .ok_or_else(|| {
                        EvidenceError(format!(
                            "{kind} counts for operation `{}` overflow the exact count limit",
                            op.name
                        ))
                    })
            })
        };
        let weakest = obligations
            .iter()
            .map(|p| p.label.clone())
            .min_by_key(|l| label_rank(l).unwrap_or(0))
            .unwrap_or_default();
        let proofs_pass = obligations.iter().all(|p| p.verdict == "pass");
        let proof_label = if proofs_pass && label_rank(&weakest).is_some() {
            weakest
        } else if obligations.iter().any(|p| p.label == "falsified") {
            "falsified".to_string()
        } else {
            "unknown".to_string()
        };
        // The strings the evidence layer has always emitted are kept as
        // *seeds*: each must resolve to a catalogue id or alias, so the
        // migration to catalogue ids cannot lose one of them.
        let buffers = obligations
            .iter()
            .any(|p| p.max_len > 0 && p.label != "proved");
        let mut legacy = vec!["compiler.preserves_timing".to_string()];
        if buffers {
            legacy.push("memory.unaliased".to_string());
        }
        // Rows the prover does not discharge stay visible as assumptions
        // (`heap-bound:unchecked` is an alias of `wir.bound.heap-unchecked`).
        for p in ev
            .proofs
            .iter()
            .filter(|p| p.op == op.name && p.verdict == "unchecked")
        {
            legacy.push(format!("{}:unchecked", p.kind));
        }
        // Every obligation recorded `not-live` means no proof exists for this
        // operation: the claim carries no proof block at all (never a label),
        // and the manifest's note says why.
        let proof = if obligations.iter().all(|p| p.verdict == "not-live") {
            None
        } else {
            let certificate = certificate_digest(ev, &op.name).ok_or_else(|| {
                EvidenceError(format!("operation `{}` has no certificates", op.name))
            })?;
            // Rule AC-4, applied by construction: every catalogue entry whose
            // `applies_to` matches this label, these claim kinds and this
            // package, closed over the catalogue edges.
            let kinds = op_claim_kinds(ev, &op.name);
            let (assumptions, discharged) = derive_claim_assumptions(
                &ev.catalogue,
                &ev.package_id,
                &proof_label,
                &kinds,
                &legacy,
                HOST_STACK,
            )
            .map_err(|e| EvidenceError(format!("operation `{}`: {e}", op.name)))?;
            Some(ProofEvidence {
                remaining_by_layer: remaining_by_layer(&ev.catalogue.catalogue, &assumptions),
                label: proof_label,
                assumptions,
                certificate,
                certificate_kind: certificate_kind(ev, &op.name).to_string(),
                stack: HOST_STACK.to_string(),
                rung: BASELINE_RUNG.to_string(),
                discharged,
            })
        };

        let negctl_ok = Evidence::all_pass_nonempty(ev.entries("negctl", &op.name));
        let mut evidence_ids: Vec<String> = ev
            .tests
            .iter()
            .filter(|t| t.op == op.name)
            .map(|t| t.id.clone())
            .chain(
                ev.proofs
                    .iter()
                    .filter(|p| p.op == op.name && p.is_live())
                    .map(|p| p.id.clone()),
            )
            .collect();
        evidence_ids.sort();
        claims.push(ClaimEvidence {
            id: format!("{symbol}_soundness"),
            symbol,
            example: status(Evidence::all_pass_nonempty(ev.entries("example", &op.name))),
            property: PropertyEvidence {
                cases: sum("property", |t| t.cases)?,
                status: status(
                    Evidence::all_pass_nonempty(ev.entries("property", &op.name)) && negctl_ok,
                ),
            },
            exhaustive: Some(ExhaustiveEvidence {
                cases: sum("exhaustive", |t| t.cases)?,
                status: status(Evidence::all_pass_nonempty(
                    ev.entries("exhaustive", &op.name),
                )),
            }),
            fuzz: Some(FuzzEvidence {
                iterations: sum("fuzz", |t| t.iterations)?,
                status: status(Evidence::all_pass_nonempty(ev.entries("fuzz", &op.name))),
            }),
            proof,
            evidence: evidence_ids,
        });
    }
    Ok(claims)
}

// ---------------------------------------------------------------------------
// Fail-closed verification
// ---------------------------------------------------------------------------

/// Failure modes of cross-checking a report against its evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvidenceCheckError {
    /// An evidence id is absent from every manifest.
    UnknownEvidence(String),
    /// A cited manifest entry did not pass.
    FailingEvidence(String),
    /// A count, label or digest disagrees with the manifests.
    EvidenceMismatch(String),
    /// A certificate file is missing, mis-hashed, or rejected by the DRAT checker.
    BadCertificate(String),
    /// The Warrant document declares something with no evidence.
    UncoveredClaim(String),
    /// A manifest was produced from a different spec or source than is on disk.
    StaleEvidence(String),
    /// The report claims no-unsafe while the certificate declares an exception.
    UnsafeContradiction(String),
    /// The manifests could not be read.
    Load(String),
    /// The same claim id appears twice in the report.
    DuplicateId(String),
    /// A trivial (collapsed-miter) certificate is presented without the
    /// `certificate_kind: "trivial-miter"` marking.
    TrivialCertificateUnmarked(String),
    /// A VER13 assumption rule (AC-1..AC-14) failed.
    Assumption(AssumptionCheckError),
    /// The report's lanes differ from the registry's, or name another lane's
    /// package (VER04i 9 check 17).
    LaneMismatch(String),
    /// The report claims more for a lane than the registry and the loader
    /// support: a stronger rung, a release or sandbox claim, more cases under
    /// a label (VER04i 9 check 24).
    LabelOverclaim(String),
}

impl fmt::Display for EvidenceCheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, m) = match self {
            Self::UnknownEvidence(m) => ("unknown evidence id", m),
            Self::FailingEvidence(m) => ("cited evidence did not pass", m),
            Self::EvidenceMismatch(m) => ("report disagrees with evidence manifest", m),
            Self::BadCertificate(m) => ("bad certificate", m),
            Self::UncoveredClaim(m) => ("Warrant declaration without evidence", m),
            Self::StaleEvidence(m) => ("stale evidence", m),
            Self::UnsafeContradiction(m) => ("unsafe claim contradicts declared exception", m),
            Self::Load(m) => ("cannot load evidence", m),
            Self::DuplicateId(m) => ("duplicate id", m),
            Self::TrivialCertificateUnmarked(m) => {
                ("trivial certificate presented as a full proof", m)
            }
            Self::LaneMismatch(m) => ("lane mismatch", m),
            Self::LabelOverclaim(m) => ("lane label overclaim", m),
            Self::Assumption(a) => return write!(f, "{a}"),
        };
        write!(f, "{name}: {m}")
    }
}

impl std::error::Error for EvidenceCheckError {}

/// Memory-safety CWE classes that "safe Rust" would exclude.
pub const MEMORY_SAFETY_CWES: [u32; 6] = [416, 787, 125, 415, 476, 190];

/// Evidence ids that are not machine-checked attestations (VER04h section 10).
pub const UNVERIFIED_PREFIX: &str = "unverified::";

/// Hold the report's recorded audit profile name to the one the caller expects.
///
/// `expected` is `Some` when the checker was told a profile (`--check ... --profile P`, which a
/// package's BUILD line may pass so that the build, not the report, pins what the package is)
/// and `None` when it was not, in which case the recorded profile stands.  A mismatch is refused.
/// The name is only a label: the profile's *content* is bound by `profile_sha256` and checked
/// in [`verify_evidence`], so a BUILD line cannot choose wording, only assert which file it means.
pub fn verify_profile(
    report: &AssuranceReport,
    expected: Option<&str>,
) -> Result<(), EvidenceCheckError> {
    match expected {
        Some(want) if want != report.profile => Err(EvidenceCheckError::EvidenceMismatch(format!(
            "report records profile `{}` but `{want}` was requested (--profile): regenerate the report \
             with the profile the package's BUILD line checks against",
            report.profile
        ))),
        _ => Ok(()),
    }
}

/// Cross-check `report` against `ev`.  On success returns the ids that were
/// accepted only as `unverified::` attestations, so callers can surface them.
pub fn verify_evidence(
    report: &AssuranceReport,
    ev: &Evidence,
) -> Result<Vec<String>, EvidenceCheckError> {
    use EvidenceCheckError as E;

    // 0. The report is about the package the evidence describes.
    if report.package != ev.package_id {
        return Err(E::EvidenceMismatch(format!(
            "report is for {} but the evidence is for {}",
            report.package, ev.package_id
        )));
    }

    // Evidence is a public, mutable value. Recheck producer-known parent/counter
    // consistency after public-field mutations, as well as during loading.
    validate_parent_verdict_consistency(
        &ev.spec,
        ev.spec.state_roles.as_ref(),
        &ev.tests,
        &ev.state_role_test_observations,
    )
    .map_err(|error| E::EvidenceMismatch(error.0))?;

    // B1: this is copied from the parsed test manifest only after its roster,
    // counters and monitor outcomes have been checked against the complete
    // source-derived call sets. Comparing the typed values rejects omitted,
    // added, reordered or changed report rows.
    if report.operation_observations != ev.operation_observations_for_report() {
        return Err(E::EvidenceMismatch(
            "operation_observations differ from the validated test manifest".into(),
        ));
    }
    if report.state_role_observations != ev.state_role_observations_for_report()
        || report.state_role_summaries != ev.state_role_summaries_for_report()
        || report.state_role_context != ev.state_role_context_for_report()
    {
        return Err(E::EvidenceMismatch(
            "by-value state-role observations, summaries, or source context differ from the validated manifest and checked source".into(),
        ));
    }

    // 0b. The audit profile the report was generated under is the file on disk.
    //     `profile_sha256` binds the exact bytes (like `spec_sha256` binds the
    //     spec), so editing `assurance-profile.json` after the report was
    //     generated is `StaleEvidence`, and a report cannot name another profile
    //     than the file's own `name`.
    if report.profile_sha256 != ev.profile.sha256 {
        return Err(E::StaleEvidence(format!(
            "report was generated from {} with digest {} but the file on disk is {}",
            crate::profile::PROFILE_FILE,
            report.profile_sha256,
            ev.profile.sha256
        )));
    }
    if report.profile != ev.profile.name {
        return Err(E::EvidenceMismatch(format!(
            "report records profile `{}` but {} is named `{}`",
            report.profile,
            crate::profile::PROFILE_FILE,
            ev.profile.name
        )));
    }

    // 1. Staleness: manifests must describe the spec and source on disk.
    if ev.test_spec_sha256 != ev.spec.sha256 {
        return Err(E::StaleEvidence(format!(
            "test manifest was generated from spec {} but the spec on disk is {}",
            ev.test_spec_sha256, ev.spec.sha256
        )));
    }
    if ev.proof_spec_sha256 != ev.spec.sha256 {
        return Err(E::StaleEvidence(
            "proof manifest was generated from a different spec".into(),
        ));
    }
    if ev.proof_source_sha256 != ev.source_sha256 {
        return Err(E::StaleEvidence(
            "proof manifest was generated from different source (src/**/*.rs)".into(),
        ));
    }

    if ev.test_source_sha256 != ev.source_sha256 {
        return Err(E::StaleEvidence(
            "test manifest was generated from different source (src/**/*.rs)".into(),
        ));
    }
    if ev.bench_source_sha256 != ev.source_sha256 {
        return Err(E::StaleEvidence(
            "bench manifest was generated from different source (src/**/*.rs)".into(),
        ));
    }

    // 1b. Source/certificate cross-check: `unsafe` in the code needs a declared
    //     exception, whatever the certificate's own fields say.
    if !ev.unsafe_source_files.is_empty() && ev.cert.unsafe_exceptions.is_empty() {
        return Err(E::UnsafeContradiction(format!(
            "source contains `unsafe` ({}) but the effect certificate declares no unsafe exception",
            ev.unsafe_source_files.join(", ")
        )));
    }

    // 1c. Every discharged obligation cites a certificate and is bound to the
    //     obligation it proves.  (Negative controls and `unchecked` rows prove
    //     nothing and are exempt.)  Full recomputation of the binding from the
    //     source is follow-up WD-009 (VER04h section 10).
    for p in ev
        .proofs
        .iter()
        .filter(|p| p.kind == "constant-time" || p.kind == "steps-bound")
    {
        if p.verdict != "pass" {
            continue;
        }
        if p.certificates.is_empty() {
            return Err(E::BadCertificate(format!(
                "{}: verdict pass but no certificate is cited",
                p.id
            )));
        }
        let h = &p.obligation_sha256;
        if h.len() != 64 || !h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(E::BadCertificate(format!(
                "{}: obligation_sha256 is missing or not 64 lowercase hex digits",
                p.id
            )));
        }
    }

    // 2. Certificates: file present, name == sha256(cnf ++ 0 ++ drat), and the
    //    DRAT checker still accepts it.
    let mut seen = BTreeSet::new();
    for p in &ev.proofs {
        for c in &p.certificates {
            if !seen.insert(c.id.clone()) {
                continue;
            }
            let cnf = read_capped(
                &ev.proofs_dir.join(format!("{}.cnf", c.id)),
                MAX_CERTIFICATE_BYTES,
            )
            .map_err(|e| E::BadCertificate(format!("{}: cnf unreadable: {}", c.id, e.0)))?;
            let drat = read_capped(
                &ev.proofs_dir.join(format!("{}.drat", c.id)),
                MAX_CERTIFICATE_BYTES,
            )
            .map_err(|e| E::BadCertificate(format!("{}: drat unreadable: {}", c.id, e.0)))?;
            let mut bytes = cnf.clone();
            bytes.push(0);
            bytes.extend_from_slice(&drat);
            if sha256_hex(&bytes) != c.id {
                return Err(E::BadCertificate(format!(
                    "{}: file contents hash to {}",
                    c.id,
                    sha256_hex(&bytes)
                )));
            }
            let (cnf_s, drat_s) = (
                String::from_utf8_lossy(&cnf),
                String::from_utf8_lossy(&drat),
            );
            drat_check::check(&cnf_s, &drat_s)
                .map_err(|e| E::BadCertificate(format!("{}: DRAT checker rejected: {e}", c.id)))?;
        }
    }

    // 3. Coverage: everything the Warrant document declares has evidence.
    let mut expected_test_ids = BTreeSet::new();
    for (name, op) in &ev.spec.claims {
        for kind in ["exhaustive", "property", "fuzz"] {
            let id = format!("warrant/{}/{kind}/{name}", ev.spec.module);
            expected_test_ids.insert(id.clone());
            let Some(entry) = ev.tests.iter().find(|t| t.id == id) else {
                return Err(E::UncoveredClaim(format!(
                    "claim `{name}` (op {op}) has no {kind} entry"
                )));
            };
            if entry.kind != kind || entry.claim != *name || entry.op != *op {
                return Err(E::EvidenceMismatch(format!(
                    "test entry `{id}` must have kind `{kind}`, claim `{name}`, and op `{op}`"
                )));
            }
        }
    }
    for name in &ev.spec.model_lemmas {
        let id = format!("warrant/{}/lemma/{name}", ev.spec.module);
        expected_test_ids.insert(id.clone());
        let Some(entry) = ev.tests.iter().find(|t| t.id == id) else {
            return Err(E::UncoveredClaim(format!(
                "model lemma `{name}` has no lemma entry"
            )));
        };
        if entry.kind != "lemma" || entry.claim != *name || !entry.op.is_empty() {
            return Err(E::EvidenceMismatch(format!(
                "model lemma entry `{id}` must have kind `lemma`, claim `{name}`, and an empty op"
            )));
        }
        if !matches!(entry.verdict.as_str(), "pass" | "fail" | "not-run")
            || entry.admitted != entry.cases
            || (entry.verdict == "pass" && entry.cases == 0)
        {
            return Err(E::EvidenceMismatch(format!(
                "model lemma entry `{id}` must report a valid verdict and admitted equal to cases"
            )));
        }
    }
    for op in ev.spec.ops.iter().filter(|op| op.has_output_bound) {
        let name = format!("{}/output-bound", op.name);
        for kind in ["exhaustive", "property", "fuzz"] {
            let id = format!("warrant/{}/{kind}/{name}", ev.spec.module);
            expected_test_ids.insert(id.clone());
            let Some(entry) = ev.tests.iter().find(|t| t.id == id) else {
                return Err(E::UncoveredClaim(format!(
                    "output-bound claim `{name}` (op {}) has no {kind} entry",
                    op.name
                )));
            };
            if entry.kind != kind || entry.claim != name || entry.op != op.name {
                return Err(E::EvidenceMismatch(format!(
                    "output-bound entry `{id}` must have kind `{kind}`, claim `{name}`, and op `{}`",
                    op.name
                )));
            }
        }
    }
    for op in ev.spec.ops.iter().filter(|op| op.has_postcondition) {
        let name = format!("{}/post", op.name);
        for kind in ["exhaustive", "property", "fuzz"] {
            let id = format!("warrant/{}/{kind}/{name}", ev.spec.module);
            expected_test_ids.insert(id.clone());
            let Some(entry) = ev.tests.iter().find(|t| t.id == id) else {
                return Err(E::UncoveredClaim(format!(
                    "postcondition claim `{name}` (op {}) has no {kind} entry",
                    op.name
                )));
            };
            if entry.kind != kind || entry.claim != name || entry.op != op.name {
                return Err(E::EvidenceMismatch(format!(
                    "postcondition entry `{id}` must have kind `{kind}`, claim `{name}`, and op `{}`",
                    op.name
                )));
            }
        }
    }
    for entry in &ev.tests {
        if (entry.kind == "lemma"
            || ["exhaustive", "property", "fuzz"].contains(&entry.kind.as_str()))
            && !expected_test_ids.contains(&entry.id)
        {
            return Err(E::EvidenceMismatch(format!(
                "test manifest contains undeclared claim-suite entry `{}`",
                entry.id
            )));
        }
        if entry
            .id
            .starts_with(&format!("warrant/{}/lemma/", ev.spec.module))
            && !expected_test_ids.contains(&entry.id)
        {
            return Err(E::EvidenceMismatch(format!(
                "test manifest contains undeclared model lemma ID `{}`",
                entry.id
            )));
        }
        if ["exhaustive", "property", "fuzz"].iter().any(|kind| {
            entry
                .id
                .starts_with(&format!("warrant/{}/{kind}/", ev.spec.module))
        }) && !expected_test_ids.contains(&entry.id)
        {
            return Err(E::EvidenceMismatch(format!(
                "test manifest contains undeclared subject-suite ID `{}`",
                entry.id
            )));
        }
    }
    for (name, _) in &ev.spec.examples {
        let id = format!("warrant/{}/example/{name}", ev.spec.module);
        if !ev.tests.iter().any(|t| t.id == id) {
            return Err(E::UncoveredClaim(format!("example `{name}` has no entry")));
        }
    }
    for op in &ev.spec.ops {
        let has = |kind: &str| ev.proofs.iter().any(|p| p.op == op.name && p.kind == kind);
        if op.has_secret && !has("constant-time") {
            return Err(E::UncoveredClaim(format!(
                "op `{}` has secret labels but no constant-time proof",
                op.name
            )));
        }
        if op.has_steps_bound && !has("steps-bound") {
            return Err(E::UncoveredClaim(format!(
                "op `{}` has a steps bound but no bound proof",
                op.name
            )));
        }
        if !report.claims.iter().any(|c| {
            ev.proofs
                .iter()
                .any(|p| p.op == op.name && p.function == c.symbol)
        }) {
            return Err(E::UncoveredClaim(format!(
                "op `{}` has no claim in the report",
                op.name
            )));
        }
    }

    // 3b. A declared unsafe exception forbids a "no unsafe" exclusion.  Judged
    //     on structured fields only (status, CWE class, evidence ids), never on
    //     the free-text reason, which a rewording would defeat:
    //       * no row may cite the no-unsafe attestation;
    //       * no memory-safety row may be `excluded`;
    //       * the classes the bounds-checked proofs do not cover (416, 415, 476,
    //         190) must stay unapproved exemptions;
    //       * 125/787 may be `discharged` only on a proof-manifest id.
    if !ev.cert.unsafe_exceptions.is_empty() {
        let proof_ids: BTreeSet<&str> = ev.proofs.iter().map(|p| p.id.as_str()).collect();
        for w in &report.weaknesses {
            let memory = MEMORY_SAFETY_CWES.contains(&w.cwe);
            let bounds_only = matches!(w.cwe, 125 | 787);
            let cites_attestation = w.evidence.iter().any(|e| e == "analyzer::no-unsafe-or-ffi");
            let excluded = w.status == WeaknessStatus::Excluded && memory;
            let uncovered_class = memory && !bounds_only && w.status != WeaknessStatus::Exemption;
            let unproven_bounds = bounds_only
                && w.status == WeaknessStatus::Discharged
                && !w.evidence.iter().any(|e| proof_ids.contains(e.as_str()));
            if cites_attestation || excluded || uncovered_class || unproven_bounds {
                return Err(E::UnsafeContradiction(format!(
                    "CWE-{} is {} without evidence compatible with the declared unsafe_code exception",
                    w.cwe,
                    w.status.as_str()
                )));
            }
        }
    }
    // 4. Every evidence id the report cites exists and passed.
    let known = ev.known_ids();
    let mut unverified = Vec::new();
    let mut check_ids = |ids: &[String]| -> Result<(), E> {
        for id in ids {
            if id.starts_with(UNVERIFIED_PREFIX) {
                unverified.push(id.clone());
                continue;
            }
            if id.starts_with("runtime-memory-safety::") && ev.cert.label == "proved" {
                continue;
            }
            match known.get(id) {
                None => return Err(E::UnknownEvidence(id.clone())),
                Some(v) if v != "pass" => {
                    return Err(E::FailingEvidence(format!("{id} has verdict {v}")));
                }
                Some(_) => {}
            }
        }
        Ok(())
    };
    for c in &report.claims {
        check_ids(&c.evidence)?;
    }
    for w in &report.weaknesses {
        check_ids(&w.evidence)?;
    }
    for x in &report.exemptions {
        check_ids(&x.evidence)?;
    }

    // 4b. VER13 assumption rules (AC-1..AC-14), before the field-by-field
    //     comparison below, so a broken assumption list is named by the rule it
    //     breaks rather than reported as a generic mismatch.  AC-10 (unused
    //     entries) is a warning here; `--strict` makes the CLI fail on it.
    check_assumptions(report, ev, false).map_err(E::Assumption)?;

    // 5. Counts, labels and digests equal what the manifests say.  Claims are
    //    matched by exact id; an id may appear once, every derived claim must be
    //    present, and nothing else may be.
    let derived = derive_claims(ev).map_err(|e| E::Load(e.0))?;
    let mut claim_ids = BTreeSet::new();
    for c in &report.claims {
        if !claim_ids.insert(c.id.as_str()) {
            return Err(E::DuplicateId(format!(
                "claim `{}` appears more than once",
                c.id
            )));
        }
    }
    for want in &derived {
        let Some(got) = report.claims.iter().find(|c| c.id == want.id) else {
            return Err(E::UncoveredClaim(format!(
                "report has no claim `{}`",
                want.id
            )));
        };
        if let (Some(wp), got_proof) = (&want.proof, got.proof.as_ref()) {
            if wp.certificate_kind == TRIVIAL_MARK
                && got_proof.map(|p| p.certificate_kind.as_str()) != Some(TRIVIAL_MARK)
            {
                return Err(E::TrivialCertificateUnmarked(format!(
                    "claim {} is backed by a collapsed-miter certificate and must say certificate_kind \"{TRIVIAL_MARK}\"",
                    want.id
                )));
            }
        }
        let fields: Vec<(&str, String, String)> = vec![
            ("symbol", got.symbol.clone(), want.symbol.clone()),
            ("example status", got.example.clone(), want.example.clone()),
            (
                "property cases",
                got.property.cases.to_string(),
                want.property.cases.to_string(),
            ),
            (
                "property status",
                got.property.status.clone(),
                want.property.status.clone(),
            ),
            (
                "exhaustive",
                format!("{:?}", got.exhaustive),
                format!("{:?}", want.exhaustive),
            ),
            (
                "fuzz",
                format!("{:?}", got.fuzz),
                format!("{:?}", want.fuzz),
            ),
            (
                "proof",
                format!("{:?}", got.proof),
                format!("{:?}", want.proof),
            ),
            (
                "evidence ids",
                format!("{:?}", got.evidence),
                format!("{:?}", want.evidence),
            ),
        ];
        for (what, g, w) in fields {
            if g != w {
                return Err(E::EvidenceMismatch(format!(
                    "claim {}: {what} is {g} but the manifest says {w}",
                    want.id
                )));
            }
        }
    }
    for c in &report.claims {
        if !derived.iter().any(|d| d.id == c.id) {
            return Err(E::UnknownEvidence(format!(
                "claim `{}` is backed by no manifest entry",
                c.id
            )));
        }
    }
    if report.claims.len() != derived.len() {
        return Err(E::EvidenceMismatch(format!(
            "report has {} claims but the manifests derive {}",
            report.claims.len(),
            derived.len()
        )));
    }
    let expected_lemmas: Vec<crate::report::ModelLemmaEvidence> = ev
        .spec
        .model_lemmas
        .iter()
        .map(|name| {
            let id = format!("warrant/{}/lemma/{name}", ev.spec.module);
            let entry = ev.tests.iter().find(|t| t.id == id);
            crate::report::ModelLemmaEvidence {
                id,
                name: name.clone(),
                cases: entry.map_or(0, |test| test.cases),
                discarded: entry.map_or(0, |test| test.discarded),
                admitted: entry.map_or(0, |test| test.admitted),
                verdict: entry.map_or_else(|| "missing".into(), |test| test.verdict.clone()),
            }
        })
        .collect();
    if report.model_lemmas != expected_lemmas {
        return Err(E::EvidenceMismatch(
            "model_lemmas do not match the source-derived lemma manifest entries".into(),
        ));
    }
    // 6. Weakness rows that rest on a proof kind are re-derived against every
    //    obligation of that kind, live or not.  A report whose CWE-400 row
    //    claims a discharge, or whose CWE-208 / CWE-400 row cites proof ids,
    //    while any steps-bound / constant-time obligation is not a ranked
    //    pass (`not-live`, `unchecked`, `fail`...) is rejected here, so the
    //    checker enforces what the generator does.
    for (cwe, kind) in [(400u32, "steps-bound"), (208u32, "constant-time")] {
        let of_kind: Vec<&ProofEntry> = ev.proofs.iter().filter(|p| p.kind == kind).collect();
        let unproven: Vec<&str> = of_kind
            .iter()
            .filter(|p| !(p.verdict == "pass" && label_rank(&p.label).is_some()))
            .map(|p| p.id.as_str())
            .collect();
        if unproven.is_empty() {
            continue;
        }
        for w in report.weaknesses.iter().filter(|w| w.cwe == cwe) {
            let cites_proof = w
                .evidence
                .iter()
                .any(|e| of_kind.iter().any(|p| p.id == *e));
            if w.status == WeaknessStatus::Discharged || cites_proof {
                return Err(E::EvidenceMismatch(format!(
                    "CWE-{cwe} is {} on {kind} proofs, but {} obligation(s) are not proven ({})",
                    w.status.as_str(),
                    unproven.len(),
                    unproven.join(", ")
                )));
            }
        }
    }
    // 6b. CWE-208 validation:
    // A CWE-208 row may be:
    // - Excluded: only if spec_all_operands_public() AND no secret ops AND no constant-time proofs/claims exist,
    //   and the row must cite NO_SECRET_OPERANDS_ATTESTATION and "capability-audit::no-secret-inputs".
    // - Exemption (not-applicable): only if spec_all_operands_public() AND no constant-time proofs exist,
    //   and the row must carry NOT_APPLICABLE_208_EXEMPTION.
    // Anything else citing NO_SECRET_OPERANDS_ATTESTATION is rejected.
    let row208 = report.weaknesses.iter().find(|w| w.cwe == 208);
    let cites_attestation = row208.is_some_and(|w| {
        w.evidence
            .iter()
            .any(|e| e == NO_SECRET_OPERANDS_ATTESTATION)
    });
    let has_not_applicable = report
        .exemptions
        .iter()
        .any(|x| x.id == NOT_APPLICABLE_208_EXEMPTION);
    let is_excluded_208 = row208.is_some_and(|w| w.status == WeaknessStatus::Excluded);

    if is_excluded_208 {
        let Some(w) = row208 else { unreachable!() };
        let has_public_attest = w
            .evidence
            .iter()
            .any(|e| e == NO_SECRET_OPERANDS_ATTESTATION);
        let has_no_secret_inputs = w
            .evidence
            .iter()
            .any(|e| e == "capability-audit::no-secret-inputs");
        if !has_public_attest || !has_no_secret_inputs {
            return Err(E::EvidenceMismatch(format!(
                "a CWE-208 row marked Excluded must cite both {NO_SECRET_OPERANDS_ATTESTATION} and capability-audit::no-secret-inputs"
            )));
        }
        let ct: Vec<&str> = ev
            .proofs
            .iter()
            .filter(|p| p.kind == "constant-time")
            .map(|p| p.id.as_str())
            .collect();
        let has_ct_claims = ev.spec.claims.iter().any(|(name, _)| {
            name.starts_with("ct_")
                || name.contains("constant-time")
                || name.contains("constant_time")
                || name.contains("secret")
        });
        let has_secret_ops = ev.spec.ops.iter().any(|o| o.has_secret);
        if !ev.spec_all_operands_public() || !ct.is_empty() || has_ct_claims || has_secret_ops {
            return Err(E::EvidenceMismatch(format!(
                "CWE-208 exclusion requires every operand labelled public, no secret operations, and no constant-time obligations/claims, but spec has {} secret ops, {} ct obligations, and ct claims = {}",
                if has_secret_ops { "some" } else { "zero" },
                ct.len(),
                has_ct_claims
            )));
        }
    } else if cites_attestation && !has_not_applicable {
        return Err(E::EvidenceMismatch(format!(
            "a CWE-208 row cites {NO_SECRET_OPERANDS_ATTESTATION} but the report does not carry \
             {NOT_APPLICABLE_208_EXEMPTION}; the attestation supports only that exemption or an excluded row"
        )));
    }
    if has_not_applicable {
        let ct: Vec<&str> = ev
            .proofs
            .iter()
            .filter(|p| p.kind == "constant-time")
            .map(|p| p.id.as_str())
            .collect();
        if !ev.spec_all_operands_public() || !ct.is_empty() {
            return Err(E::EvidenceMismatch(format!(
                "{NOT_APPLICABLE_208_EXEMPTION} needs every operand labelled public and no constant-time \
                 obligation, but the spec {} and the proof manifest has {} constant-time obligation(s)",
                if ev.spec_all_operands_public() {
                    "does"
                } else {
                    "does not"
                },
                ct.len()
            )));
        }
    }
    // 6c. CWE-409 (decompression bomb) is re-derived from the Warrant document
    //     and the test manifest, in both directions, so a report can neither
    //     exclude the class for a package whose document bounds an output
    //     (a false exclusion, the old behaviour for every package) nor claim a
    //     discharge the manifest does not support.
    //
    //       document has an `output` bound row, row is `excluded`  -> rejected
    //       row is `discharged` and the derived facts are not clean -> rejected
    //       row is `discharged` and cites other ids than the derived ones
    //                                                              -> rejected
    //       row is `discharged` and the document has no `output` row -> rejected
    //       row is an exemption (nothing generates one)            -> rejected
    //
    //     (A package that decompresses but whose document has no `output` row
    //     cannot reach a report at all: the generator's matrix is an open row.)
    let facts = ev.decompression_bounds();
    for w in report.weaknesses.iter().filter(|w| w.cwe == 409) {
        match w.status {
            WeaknessStatus::Excluded if !facts.ops.is_empty() => {
                return Err(E::EvidenceMismatch(format!(
                    "CWE-409 is excluded, but the Warrant document bounds the output of {} \
                     (an `output` row): a package that expands its input is not excluded",
                    facts.ops.join(", ")
                )));
            }
            // The recorded profile is the report's own statement of what the package is.  A
            // profile that decompresses applies CWE-409 whatever the Warrant document says
            // (a decompressor whose document forgot its `output` row would otherwise be
            // excluded), so an exclusion under it is a contradiction, not a finding.
            WeaknessStatus::Excluded if ev.profile.decompresses() => {
                return Err(E::EvidenceMismatch(format!(
                    "CWE-409 is excluded, but the bound profile `{}` is a decompressor (attacker-controlled \
                     input is expanded): the class applies and must be discharged from `output`/`heap` bound rows",
                    ev.profile.name
                )));
            }
            WeaknessStatus::Excluded => {}
            WeaknessStatus::Discharged => {
                if facts.ops.is_empty() {
                    return Err(E::EvidenceMismatch(
                        "CWE-409 is discharged on output/heap bounds, but the Warrant document declares no `output` row".into(),
                    ));
                }
                if !facts.unproven.is_empty() {
                    return Err(E::EvidenceMismatch(format!(
                        "CWE-409 is discharged, but the bound evidence is incomplete: {}",
                        facts.unproven.join("; ")
                    )));
                }
                let mut cited = w.evidence.clone();
                cited.sort();
                if cited != facts.ids {
                    return Err(E::EvidenceMismatch(format!(
                        "CWE-409 cites {} evidence ids but the manifest's passing output-bound suites are {}",
                        cited.len(),
                        facts.ids.len()
                    )));
                }
            }
            WeaknessStatus::Exemption => {
                return Err(E::EvidenceMismatch(
                    "CWE-409 is recorded as an exemption, which no generator produces".into(),
                ));
            }
        }
    }
    let want_rungs = ev.rungs();
    if report.rungs != want_rungs {
        return Err(E::EvidenceMismatch(format!(
            "rungs are {:?} but the manifests say {:?}",
            report.rungs, want_rungs
        )));
    }

    // Lane rungs: re-derived from the registry and the lane artifacts, never
    // from the Rust manifests above (VER04i 8.3).
    use crate::lane_report::{compare_lane_rungs, LaneDiff};
    match compare_lane_rungs(&report.lanes, &ev.lanes) {
        Ok(()) => {}
        Err(LaneDiff::Mismatch(m)) => return Err(E::LaneMismatch(m)),
        Err(LaneDiff::Overclaim(m)) => return Err(E::LabelOverclaim(m)),
        Err(LaneDiff::Stale(m)) => return Err(E::StaleEvidence(m)),
    }

    Ok(unverified)
}

// ---------------------------------------------------------------------------
// Package identity
// ---------------------------------------------------------------------------

/// The `version = "..."` of the `[package]` table of a `Cargo.toml`.
///
/// Only that table is consulted: a `version = "..."` line in `[dependencies]`
/// (spelled one key per line), in a `[dependencies.foo]` sub-table or in
/// `[workspace.package]` is not the package's version and must not be reported
/// as it.  Comments and blank lines are skipped; `version.workspace = true` is
/// refused because the version then lives elsewhere.
pub fn package_version(cargo_toml: &str) -> Result<String, EvidenceError> {
    let mut in_package = false;
    for raw in cargo_toml.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_package = line.split('#').next().map(str::trim_end) == Some("[package]");
            continue;
        }
        if !in_package {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key == "version.workspace" {
            return err("Cargo.toml [package] inherits its version from the workspace".to_string());
        }
        if key != "version" {
            continue;
        }
        if let Some(rest) = value.trim().strip_prefix('"') {
            if let Some(end) = rest.find('"') {
                let version = &rest[..end];
                let tail = rest[end + 1..].trim();
                if !version.is_empty() && (tail.is_empty() || tail.starts_with('#')) {
                    return Ok(version.to_string());
                }
            }
        }
        return err("Cargo.toml [package] has a malformed `version`".to_string());
    }
    err("Cargo.toml has no `version = \"...\"` in its [package] table".to_string())
}

#[cfg(test)]
mod operation_observation_tests {
    use super::*;

    fn op() -> OpFacts {
        OpFacts {
            name: "step".into(),
            has_output_bound: true,
            has_heap_bound: true,
            has_postcondition: true,
            postcondition_rows: 1,
            ..OpFacts::default()
        }
    }

    fn observation() -> OperationObservation {
        OperationObservation {
            test_id: "warrant/b1/property/step/output-bound".into(),
            op: "step".into(),
            calls_attempted: 1,
            calls_completed: 1,
            host_unreachable: 0,
            worker_entered: Some(1),
            heap_measurements: Some(1),
            max_peak: Some(Some(0)),
            heap_bound_checks: Some(1),
            heap_bound_violations: Some(0),
            post_outside_refinement: Some(0),
            post_refinement_unavailable: Some(0),
            post_rows: Some(vec![crate::report::PostRowObservation {
                row: 1,
                satisfied: 1,
                violated: 0,
                unevaluable: 0,
                not_reached: 0,
            }]),
            output_checks: Some(1),
            output_passed: Some(1),
            output_violations: Some(0),
            output_unevaluable: Some(0),
            monitor_failures: vec![],
        }
    }

    fn test_entry(observation: OperationObservation, verdict: &str) -> TestEntry {
        TestEntry {
            id: observation.test_id.clone(),
            kind: "property".into(),
            op: "step".into(),
            claim: "step/output-bound".into(),
            verdict: verdict.into(),
            cases: 1,
            unreachable_by_type: 0,
            operation_observations: Some(vec![observation]),
            ..TestEntry::default()
        }
    }

    #[test]
    fn combined_zero_peak_observation_satisfies_all_success_equations() {
        let test = test_entry(observation(), "pass");
        let obs = test.operation_observations.as_ref().unwrap()[0].clone();
        check_operation_observation_shape(&test, &obs, &op()).unwrap();
    }

    #[test]
    fn backtick_quoted_generated_operation_notes_match_the_typed_failure_kind() {
        let mut obs = observation();
        obs.heap_bound_violations = Some(1);
        obs.monitor_failures.push(crate::report::MonitorFailure {
            call_index: 1,
            kind: "heap-bound".into(),
            row: None,
            note: "bound-heap-exceeded: `step` reached 128 bytes against a heap bound of 64".into(),
        });
        let test = test_entry(obs, "fail");
        let obs = test.operation_observations.as_ref().unwrap()[0].clone();
        check_operation_observation_shape(&test, &obs, &op()).unwrap();
    }

    #[test]
    fn missing_explicit_zero_feature_counts_refuse() {
        let mut obs = observation();
        obs.heap_bound_violations = None;
        let test = test_entry(obs, "pass");
        let obs = test.operation_observations.as_ref().unwrap()[0].clone();
        let error = check_operation_observation_shape(&test, &obs, &op()).unwrap_err();
        assert!(error.0.contains("heap comparison fields"));
    }

    #[test]
    fn a_recorded_post_failure_cannot_become_a_passing_parent() {
        let mut obs = observation();
        obs.post_rows.as_mut().unwrap()[0].satisfied = 0;
        obs.post_rows.as_mut().unwrap()[0].violated = 1;
        obs.monitor_failures.push(crate::report::MonitorFailure {
            call_index: 1,
            kind: "postcondition".into(),
            row: Some(1),
            note: "postcondition-violated: step row 1".into(),
        });
        let test = test_entry(obs, "pass");
        let obs = test.operation_observations.as_ref().unwrap()[0].clone();
        let error = check_operation_observation_shape(&test, &obs, &op()).unwrap_err();
        assert!(error.0.contains("contradicts a passing parent"));
    }

    #[test]
    fn a_post_violation_without_its_note_is_rejected_even_on_a_failed_parent() {
        let mut obs = observation();
        obs.post_rows.as_mut().unwrap()[0].satisfied = 0;
        obs.post_rows.as_mut().unwrap()[0].violated = 1;
        let test = test_entry(obs, "fail");
        let obs = test.operation_observations.as_ref().unwrap()[0].clone();
        let error = check_operation_observation_shape(&test, &obs, &op()).unwrap_err();
        assert!(error.0.contains("post row 1 monitor failures"));
    }

    #[test]
    fn host_unreachable_is_only_a_valid_passing_skip_with_matching_suite_count() {
        let mut obs = observation();
        obs.calls_attempted = 2;
        obs.calls_completed = 1;
        obs.host_unreachable = 1;
        obs.worker_entered = Some(1);
        obs.heap_measurements = Some(1);
        obs.heap_bound_checks = Some(1);
        obs.post_rows.as_mut().unwrap()[0].satisfied = 1;
        obs.output_checks = Some(1);
        obs.output_passed = Some(1);
        let mut test = test_entry(obs, "pass");
        test.unreachable_by_type = 1;
        let spec = SpecFacts {
            module: "b1".into(),
            ops: vec![op()],
            ..SpecFacts::default()
        };
        check_mixed_observations(&spec, std::slice::from_ref(&test)).unwrap();
        test.unreachable_by_type = 0;
        assert!(check_mixed_observations(&spec, &[test])
            .unwrap_err()
            .0
            .contains("unreachable_by_type"));
    }

    #[test]
    fn mixed_profile_requires_the_exact_checked_positive_operation_roster() {
        let obs = observation();
        let mut test = test_entry(obs, "pass");
        let spec = SpecFacts {
            module: "b1".into(),
            claim_operations: vec![("step/output-bound".into(), vec!["step".into()])],
            ops: vec![op()],
            ..SpecFacts::default()
        };
        check_mixed_observations(&spec, std::slice::from_ref(&test)).unwrap();

        test.operation_observations = None;
        assert!(check_mixed_observations(&spec, &[test.clone()])
            .unwrap_err()
            .0
            .contains("missing required operation_observations"));

        test.operation_observations = Some(vec![observation(), {
            let mut extra = observation();
            extra.op = "other".into();
            extra
        }]);
        assert!(check_mixed_observations(&spec, &[test])
            .unwrap_err()
            .0
            .contains("roster"));
    }

    #[test]
    fn repeated_monitor_failures_cannot_exceed_aggregate_opportunities() {
        let mut obs = observation();
        obs.calls_attempted = 2;
        obs.calls_completed = 1;
        obs.worker_entered = Some(1);
        obs.heap_measurements = Some(1);
        obs.heap_bound_checks = Some(1);
        obs.monitor_failures = vec![
            crate::report::MonitorFailure {
                call_index: 1,
                kind: "heap-bound-unevaluable".into(),
                row: None,
                note: "heap-bound-unevaluable: step heap expression".into(),
            },
            crate::report::MonitorFailure {
                call_index: 2,
                kind: "heap-bound-unevaluable".into(),
                row: None,
                note: "heap-bound-unevaluable: step heap expression".into(),
            },
        ];
        let test = test_entry(obs, "fail");
        let obs = test.operation_observations.as_ref().unwrap()[0].clone();
        let error = check_operation_observation_shape(&test, &obs, &op()).unwrap_err();
        assert!(error.0.contains("aggregate opportunity"));
    }

    #[test]
    fn failure_budget_matches_the_manifest_entry_renderer_at_the_boundary() {
        const LIMIT: usize = 1024 * 1024;
        let mut failure = crate::report::MonitorFailure {
            call_index: 1,
            kind: "allocation-cap".into(),
            row: None,
            note: String::new(),
        };
        let empty_len = monitor_failure_entry_bytes(&failure);
        failure.note = "x".repeat(LIMIT - empty_len);
        assert_eq!(monitor_failure_entry_bytes(&failure), LIMIT);
        failure.note.push('x');
        assert_eq!(monitor_failure_entry_bytes(&failure), LIMIT + 1);

        failure.note = "a\u{0085}b\n\"\\".into();
        let actual = monitor_failure_entry_bytes(&failure);
        let expected = coding_adventures_test_bootstrap::manifest::Json::obj([
            (
                "call_index",
                coding_adventures_test_bootstrap::manifest::Json::Num(1),
            ),
            (
                "kind",
                coding_adventures_test_bootstrap::manifest::Json::Str("allocation-cap".into()),
            ),
            (
                "note",
                coding_adventures_test_bootstrap::manifest::Json::Str(failure.note.clone()),
            ),
        ])
        .render()
        .len();
        assert_eq!(actual, expected);
    }
}

#[cfg(test)]
mod state_role_validation_tests {
    use super::*;
    use coding_adventures_warrant_grammar::binding::StateRole;
    use coding_adventures_warrant_grammar::evidence::state_roles::{
        ClosureRowIdentity, InitExampleIdentity,
    };

    fn step_role() -> CheckedStateRole {
        CheckedStateRole {
            op: "advance".into(),
            role: StateRole::Step,
            role_inv: "Inv".into(),
            state_type: "State".into(),
            closure: Some(ClosureRowIdentity {
                row: 1,
                expression_sha256: "a".repeat(64),
            }),
            init_example: None,
            init_argument: None,
        }
    }

    fn step_observation(test_id: &str) -> StateRoleObservation {
        StateRoleObservation {
            test_id: test_id.into(),
            op: "advance".into(),
            role: "step".into(),
            role_inv: "Inv".into(),
            state_type: "State".into(),
            calls_attempted: 1,
            calls_completed: 1,
            closure_row: Some(Some(1)),
            closure_row_sha256: Some("a".repeat(64)),
            post_outside_refinement: Some(0),
            post_refinement_unavailable: Some(0),
            closure_reached: Some(1),
            closure_satisfied: Some(1),
            closure_violated: Some(0),
            closure_unevaluable: Some(0),
            closure_not_reached: Some(0),
            true_antecedent_satisfied: Some(1),
            init_example: None,
            init_example_sha256: None,
            init_config_sha256: None,
            init_config_type: None,
            init_no_argument: None,
            init_admitted_completed: None,
        }
    }

    fn nullary_init_role() -> CheckedStateRole {
        CheckedStateRole {
            op: "start".into(),
            role: StateRole::Init,
            role_inv: "Inv".into(),
            state_type: "State".into(),
            closure: None,
            init_example: Some(InitExampleIdentity {
                name: "start_honest".into(),
                expression_sha256: "a".repeat(64),
                argument: coding_adventures_warrant_grammar::evidence::state_roles::InitArgumentIdentity::NoArgument,
            }),
            init_argument: Some(coding_adventures_warrant_grammar::evidence::state_roles::InitArgumentKind::NoArgument),
        }
    }

    fn nullary_init_observation(
        test_id: &str,
        attempted: u64,
        completed: u64,
        admitted: u64,
    ) -> StateRoleObservation {
        StateRoleObservation {
            test_id: test_id.into(),
            op: "start".into(),
            role: "init".into(),
            role_inv: "Inv".into(),
            state_type: "State".into(),
            calls_attempted: attempted,
            calls_completed: completed,
            closure_row: None,
            closure_row_sha256: None,
            post_outside_refinement: None,
            post_refinement_unavailable: None,
            closure_reached: None,
            closure_satisfied: None,
            closure_violated: None,
            closure_unevaluable: None,
            closure_not_reached: None,
            true_antecedent_satisfied: None,
            init_example: Some("start_honest".into()),
            init_example_sha256: Some("a".repeat(64)),
            init_config_sha256: None,
            init_config_type: None,
            init_no_argument: Some(true),
            init_admitted_completed: Some(admitted),
        }
    }

    fn test_entry(name: &str, verdict: &str) -> TestEntry {
        TestEntry {
            id: format!("warrant/model/example/{name}"),
            kind: "example".into(),
            verdict: verdict.into(),
            ..TestEntry::default()
        }
    }

    fn one_role_spec(role: CheckedStateRole, example: &str) -> SpecFacts {
        SpecFacts {
            module: "model".into(),
            examples: vec![(example.into(), role.op.clone())],
            example_operations: vec![(example.into(), vec![role.op.clone()])],
            ops: vec![OpFacts {
                name: role.op.clone(),
                ..OpFacts::default()
            }],
            state_roles: Some(CheckedStateRolePlan {
                spec_sha256: "b".repeat(64),
                bindings_sha256: "c".repeat(64),
                roles: vec![role],
            }),
            ..SpecFacts::default()
        }
    }

    #[test]
    fn source_derived_step_roster_and_summary_accept_only_consistent_witnesses() {
        let role = step_role();
        let spec = one_role_spec(role.clone(), "step_ok");
        let test = test_entry("step_ok", "pass");
        let observation = step_observation(&test.id);
        let by_test = BTreeMap::from([(test.id.clone(), Some(vec![observation.clone()]))]);
        check_state_role_observations(&spec, std::slice::from_ref(&test), &by_test, false).unwrap();
        let summary = derive_state_role_summary(
            &role,
            std::slice::from_ref(&test),
            &BTreeMap::from([(test.id.clone(), vec![observation.clone()])]),
            "model",
        );
        assert_eq!(summary.closure.as_deref(), Some("evidenced"));

        let mut forged = observation;
        forged.closure_row_sha256 = Some("d".repeat(64));
        let invalid = BTreeMap::from([(test.id.clone(), Some(vec![forged]))]);
        assert!(
            check_state_role_observations(&spec, std::slice::from_ref(&test), &invalid, false)
                .is_err()
        );

        let missing = BTreeMap::from([(test.id.clone(), None)]);
        assert!(
            check_state_role_observations(&spec, std::slice::from_ref(&test), &missing, false)
                .is_err()
        );

        let mut contradicted = step_observation(&test.id);
        contradicted.closure_violated = Some(1);
        contradicted.closure_satisfied = Some(0);
        contradicted.closure_reached = Some(1);
        contradicted.true_antecedent_satisfied = Some(0);
        let summary = derive_state_role_summary(
            &role,
            std::slice::from_ref(&test),
            &BTreeMap::from([(test.id.clone(), vec![contradicted])]),
            "model",
        );
        assert_eq!(summary.closure.as_deref(), Some("open"));

        let passing_test = test_entry("step_ok", "pass");
        let failing_test = test_entry("step_bad", "fail");
        let spec_with_two_examples = SpecFacts {
            examples: vec![
                ("step_ok".into(), "advance".into()),
                ("step_bad".into(), "advance".into()),
            ],
            example_operations: vec![
                ("step_ok".into(), vec!["advance".into()]),
                ("step_bad".into(), vec!["advance".into()]),
            ],
            ..spec
        };
        let mut bad_row = step_observation(&failing_test.id);
        bad_row.closure_satisfied = Some(0);
        bad_row.closure_violated = Some(1);
        bad_row.true_antecedent_satisfied = Some(0);
        let summary = derive_state_role_summary(
            &role,
            &[passing_test.clone(), failing_test.clone()],
            &BTreeMap::from([
                (
                    passing_test.id.clone(),
                    vec![step_observation(&passing_test.id)],
                ),
                (failing_test.id.clone(), vec![bad_row]),
            ]),
            "model",
        );
        assert_eq!(summary.closure.as_deref(), Some("open"));

        let mut nonpositive = test_entry("step_ok", "pass");
        nonpositive.kind = "negctl".into();
        let invalid = BTreeMap::from([(
            nonpositive.id.clone(),
            Some(vec![step_observation(&nonpositive.id)]),
        )]);
        assert!(check_state_role_observations(
            &spec_with_two_examples,
            &[nonpositive],
            &invalid,
            false
        )
        .is_err());
    }

    #[test]
    fn init_witness_is_selected_by_exact_example_id_and_pass_verdict() {
        let role = CheckedStateRole {
            op: "start".into(),
            role: StateRole::Init,
            role_inv: "Inv".into(),
            state_type: "State".into(),
            closure: None,
            init_example: Some(InitExampleIdentity {
                name: "start_honest".into(),
                expression_sha256: "a".repeat(64),
                argument: coding_adventures_warrant_grammar::evidence::state_roles::InitArgumentIdentity::Ground {
                    config_sha256: "b".repeat(64),
                    config_type: "Config".into(),
                },
            }),
            init_argument: Some(coding_adventures_warrant_grammar::evidence::state_roles::InitArgumentKind::Ground { config_type: "Config".into() }),
        };
        let spec = one_role_spec(role.clone(), "start_honest");
        let test = test_entry("start_honest", "pass");
        let observation = StateRoleObservation {
            test_id: test.id.clone(),
            op: "start".into(),
            role: "init".into(),
            role_inv: "Inv".into(),
            state_type: "State".into(),
            calls_attempted: 1,
            calls_completed: 1,
            closure_row: None,
            closure_row_sha256: None,
            post_outside_refinement: None,
            post_refinement_unavailable: None,
            closure_reached: None,
            closure_satisfied: None,
            closure_violated: None,
            closure_unevaluable: None,
            closure_not_reached: None,
            true_antecedent_satisfied: None,
            init_example: Some("start_honest".into()),
            init_example_sha256: Some("a".repeat(64)),
            init_config_sha256: Some("b".repeat(64)),
            init_config_type: Some("Config".into()),
            init_no_argument: None,
            init_admitted_completed: Some(1),
        };
        let by_test = BTreeMap::from([(test.id.clone(), Some(vec![observation.clone()]))]);
        check_state_role_observations(&spec, std::slice::from_ref(&test), &by_test, false).unwrap();
        let summary = derive_state_role_summary(
            &role,
            std::slice::from_ref(&test),
            &BTreeMap::from([(test.id.clone(), vec![observation])]),
            "model",
        );
        assert_eq!(summary.init.as_deref(), Some("evidenced"));

        let failed_test = test_entry("start_honest", "fail");
        let summary = derive_state_role_summary(
            &role,
            std::slice::from_ref(&failed_test),
            &BTreeMap::new(),
            "model",
        );
        assert_eq!(summary.init.as_deref(), Some("not-stated"));
    }

    #[test]
    fn nullary_init_counters_are_execution_facts_but_credit_requires_pass() {
        let role = nullary_init_role();
        let spec = one_role_spec(role.clone(), "start_honest");

        let passing = test_entry("start_honest", "pass");
        let pass_observation = nullary_init_observation(&passing.id, 1, 1, 1);
        check_state_role_observations(
            &spec,
            std::slice::from_ref(&passing),
            &BTreeMap::from([(passing.id.clone(), Some(vec![pass_observation.clone()]))]),
            false,
        )
        .unwrap();
        let pass_summary = derive_state_role_summary(
            &role,
            std::slice::from_ref(&passing),
            &BTreeMap::from([(passing.id.clone(), vec![pass_observation])]),
            "model",
        );
        assert_eq!(pass_summary.init.as_deref(), Some("evidenced"));
        assert_eq!(pass_summary.init_no_argument, Some(true));
        assert!(pass_summary.init_config_sha256.is_none());
        assert!(pass_summary.init_config_type.is_none());

        let false_model = test_entry("start_honest", "fail");
        let returned_but_false = nullary_init_observation(&false_model.id, 1, 1, 1);
        check_state_role_observations(
            &spec,
            std::slice::from_ref(&false_model),
            &BTreeMap::from([(
                false_model.id.clone(),
                Some(vec![returned_but_false.clone()]),
            )]),
            false,
        )
        .unwrap();
        let false_summary = derive_state_role_summary(
            &role,
            std::slice::from_ref(&false_model),
            &BTreeMap::from([(false_model.id.clone(), vec![returned_but_false])]),
            "model",
        );
        assert_eq!(false_summary.init.as_deref(), Some("not-stated"));

        let panic = test_entry("start_honest", "fail");
        let panicked = nullary_init_observation(&panic.id, 1, 0, 0);
        check_state_role_observations(
            &spec,
            std::slice::from_ref(&panic),
            &BTreeMap::from([(panic.id.clone(), Some(vec![panicked.clone()]))]),
            false,
        )
        .unwrap();
        let panic_summary = derive_state_role_summary(
            &role,
            std::slice::from_ref(&panic),
            &BTreeMap::from([(panic.id.clone(), vec![panicked])]),
            "model",
        );
        assert_eq!(panic_summary.init.as_deref(), Some("not-stated"));
    }

    #[test]
    fn load_spec_derives_roles_from_the_exact_raw_binding_bytes() {
        const SPEC: &str = r#"warrant role_demo v1
  record State(flag: Bool)
  model invariant(s: State) -> Bool = s.flag == true
  op make(config: Option<Bool>) -> State
  labels make:
    config public
  op step(pre: State, input: Bool) -> (Bool, State)
  labels step:
    pre public
    input public
  ensures step:
    invariant(pre) => invariant(result.1)
  example initial_witness:
    invariant(make(Some(true))) == true
"#;
        let bindings = r#"package role_demo
revision 0.0.0
spec code/specs/role_demo.warrant
output code/packages/rust/role_demo/tests/generated/role_demo.rs
seed 1
property_cases 1
fuzz_iterations 1
negctl_fuzz_iterations 1
op make export=make faults=bad state_role=init role_inv=invariant init_example=initial_witness
op step export=step faults=bad state_role=step role_inv=invariant
"#;
        let spec = load_spec_bytes(SPEC.as_bytes(), Some(bindings.as_bytes())).unwrap();

        let plan = spec.state_roles.as_ref().unwrap();
        assert_eq!(plan.spec_sha256, sha256_hex(SPEC.as_bytes()));
        assert_eq!(plan.bindings_sha256, sha256_hex(bindings.as_bytes()));
        assert_eq!(
            plan.roles
                .iter()
                .map(|role| role.op.as_str())
                .collect::<Vec<_>>(),
            vec!["make", "step"]
        );
        assert_eq!(plan.roles[1].closure.as_ref().unwrap().row, 1);
        assert_eq!(
            plan.roles[0].init_example.as_ref().unwrap().name,
            "initial_witness"
        );
    }
}
