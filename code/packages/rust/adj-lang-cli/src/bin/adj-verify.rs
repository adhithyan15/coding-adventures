//! `adj-verify` — re-execute an ADJ program's reasoning and report, step by
//! step, whether it still holds (`ADJ-REASON-MATH.md` §E.5, §E.6).
//!
//! # What this is for
//!
//! `adj-lang-cli` answers a question and prints a trail. That trail is
//! **testimony**: the engine describing its own work, in a format a confidently
//! wrong system produces just as fluently. `adj-verify` reads the same program
//! and *does the work again* — re-unifying every fact and rule, re-running every
//! negated subgoal to confirm the absence is still an absence, re-multiplying
//! every log-odds contribution, and checking every quoted span against the
//! snapshot it was pinned to. What survives that is **evidence**.
//!
//! # It is not `adj-replay`
//!
//! `adj-replay` (ADJ08) lints a whole trail artifact — extraction, checkers,
//! dialogue, engine — and may re-invoke a model. `adj-verify` never invokes a
//! model and never leaves this process: it is the deep re-execution *inside* one
//! engine artifact. ADJ08's linter should call this, not reimplement it.
//!
//! # Offline, always
//!
//! No network access, by construction — there is no HTTP client in this binary.
//! Quotes are checked against the **pinned snapshot** whose bytes the caller
//! supplies via `--snapshots <DIR>` (files named by their lowercase SHA-256
//! hex). `locator`s are spider-authored strings from untrusted pages; fetching
//! one would turn every audit run into a request aimed by whoever landed a
//! single KB entry. Live re-fetch, when it exists, belongs behind ADJ39's
//! adapter registry — not here.
//!
//! # Output
//!
//! ```json
//! { "verified": false, "fully_verified": false,
//!   "totals": {"steps": 12, "rechecked": 11, "quotes_verified": 4},
//!   "first_failure": {"query":"...", "index":3, "kind":"FromNegation",
//!                     "logic":"negated_goal_provable"},
//!   "queries": [ {"query":"...", "proofs":[ {"steps":[ ... ]} ]} ] }
//! ```
//!
//! Exit status is **1 unless everything the program asks for was re-checked and
//! held**, so this composes into CI as a gate rather than as something a human
//! has to read. It fails closed (§E.5.1): a run that checked nothing, or a
//! program using a construct this tool does not re-check (listed in
//! `unchecked`), is not `verified`.
//!
//! # It is not independent of the engine
//!
//! The program is parsed, lowered, searched and computed by the same crates the
//! CLI used. A bug in lowering, resolution or `compute` is reproduced here, not
//! caught. What this tool does catch is a step that does not follow from the
//! clause it names, and a quote that is not in its pinned source.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use adj_lang::lower::LoweredProgram;
use adj_lang::{compile_with_imports, ImportLimits};
use adj_lang_cli::trace_json::{derivation_tree_json, exact_operand_json, jnum};
use adj_lang_cli::{esc, payload, query_echo, query_uses_recall, sensitive_input, FsProvider};
use cli_builder::types::ParserOutput;
use cli_builder::{load_spec_from_str, write_output, Parser, utf8_args};
use logic_core::{unify, LogicVar, Substitution, Term};
use logic_engine::{
    compute::Derived, differential, enumerate_all, enumerate_governing_within, recheck_narrowings,
    verify_derived, verify_proof, verify_quote, ComputationFailure, ComputationStatus, ContentHash,
    ContextOrder, DerivationOrigin, DerivedVerification, EvidenceGroup, GovernStatus,
    KnowledgeBase, LogicFailure, LogicStatus, LrAggregateWarning, NarrowingCheck, Proof, ProofStep,
    Provenance, QuoteMiss, QuoteStatus, SearchBudget, SnapshotStore, StepVerification,
    TraceVerification, UnverifiedReason,
};

const SPEC: &str = r#"{
  "cli_builder_spec_version": "1.0",
  "name": "adj-verify",
  "description": "Re-execute an .adj program's reasoning and report, step by step, whether it still holds. Offline: quotes are checked against pinned snapshots, never re-fetched.",
  "version": "0.1.0",
  "arguments": [
    {"id": "program", "name": "PROGRAM", "description": "Path to a .adj program (rulebook + case)", "type": "string", "required": true}
  ],
  "flags": [
    {"id": "snapshots", "long": "snapshots", "description": "Directory of pinned source snapshots, each file named by its lowercase SHA-256 hex", "type": "directory", "value_name": "DIR"}
  ]
}"#;

// ---------------------------------------------------------------------------
// A snapshot store backed by a directory of content-addressed files
// ---------------------------------------------------------------------------

/// Reads snapshot bytes from a directory whose filenames are the lowercase
/// SHA-256 hex of their contents.
///
/// Two properties matter more than convenience here:
///
/// - **The filename is never used as a path fragment from untrusted input.**
///   The hex comes from [`ContentHash::as_hex`], which by construction is 64
///   lowercase hex characters — no separators, no `..`, nothing that could walk
///   out of `root`.
/// - **The bytes are re-hashed after reading.** A store that trusted the
///   filename would let anyone who can write into that directory make an
///   arbitrary document answer to a pinned hash, which is exactly the
///   substitution the pinning exists to prevent.
struct DirSnapshots {
    root: PathBuf,
    /// Hash → verified bytes, so a document is read and hashed **once** per run
    /// no matter how many steps quote it.
    ///
    /// Without this, cost is `O(steps × snapshot_size)`: a program with ten
    /// thousand quoting steps against a 50 MB pinned document would drive
    /// hundreds of gigabytes of reads and SHA-256 through what is advertised as
    /// a cheap offline check. The step count comes from the `.adj` program, so
    /// that multiplier is chosen by whoever wrote the input.
    cache: RefCell<HashMap<String, Option<Vec<u8>>>>,
    /// The same documents as validated text, shared rather than copied: every
    /// audited fact reads one.
    texts: RefCell<HashMap<String, Option<Arc<str>>>>,
}

/// Largest snapshot this tool will read into memory.
///
/// 64 MiB is far above any real cited document. The cap is enforced on the
/// **read itself**, not on `metadata().len()`, because a size read from `stat`
/// is not the amount that will actually be read: a character device such as
/// `/dev/zero` reports `st_size == 0` yet streams forever, so a metadata-based
/// cap would wave it straight through into an unbounded allocation. It also
/// closes the `metadata`→`read` TOCTOU, where a small file is swapped for a
/// large one between the two syscalls.
const MAX_SNAPSHOT_BYTES: u64 = 64 * 1024 * 1024;

impl DirSnapshots {
    fn read_verified(&self, hash: &ContentHash) -> Option<Vec<u8>> {
        let path = self.root.join(hash.as_hex());
        // Only a regular file is a snapshot. Rejecting symlinks/devices/FIFOs
        // outright means the read below cannot be aimed at `/dev/zero` at all;
        // `symlink_metadata` does NOT follow the final link, so a link posing as
        // a hash-named file is refused here rather than followed.
        if !fs::symlink_metadata(&path).ok()?.file_type().is_file() {
            return None;
        }
        // Bound the READ, not a reported size. `take(cap + 1)` stops one byte
        // past the ceiling, so an over-large (or infinite) file is detected by
        // overshoot instead of trusting `st_size`.
        let mut file = fs::File::open(&path).ok()?;
        let mut bytes = Vec::new();
        file.by_ref()
            .take(MAX_SNAPSHOT_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_SNAPSHOT_BYTES {
            return None;
        }
        // Re-derive rather than believe the filename: anyone who can write into
        // this directory could otherwise make an arbitrary document answer to a
        // pinned hash, which is the exact substitution pinning prevents.
        hash.matches(&bytes).then_some(bytes)
    }
}

impl SnapshotStore for DirSnapshots {
    fn get_text(&self, hash: &ContentHash) -> Option<Arc<str>> {
        if let Some(hit) = self.texts.borrow().get(hash.as_hex()) {
            return hit.clone();
        }
        let result: Option<Arc<str>> = self
            .read_verified(hash)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map(Arc::from);
        self.texts
            .borrow_mut()
            .insert(hash.as_hex().to_string(), result.clone());
        result
    }

    fn get(&self, hash: &ContentHash) -> Option<Vec<u8>> {
        if let Some(hit) = self.cache.borrow().get(hash.as_hex()) {
            return hit.clone();
        }
        let result = self.read_verified(hash);
        self.cache
            .borrow_mut()
            .insert(hash.as_hex().to_string(), result.clone());
        result
    }
}

/// A store that has nothing, used when `--snapshots` was not given. Quote
/// checks then report `Unverified(SnapshotUnavailable)` — honest, never a pass.
struct EmptyStore;

impl SnapshotStore for EmptyStore {
    fn get(&self, _hash: &ContentHash) -> Option<Vec<u8>> {
        None
    }
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

/// The stable machine-readable name of a logic failure.
///
/// Deliberately a closed set of snake_case tags rather than `format!("{:?}")`:
/// a CI gate greps these, and a Debug rendering is not an interface.
fn logic_json(status: &LogicStatus) -> String {
    let tag = match status {
        LogicStatus::ReChecked => return "\"rechecked\"".to_string(),
        LogicStatus::Failed(f) => match f {
            LogicFailure::UnknownFact(_) => "unknown_fact",
            LogicFailure::UnknownRule(_) => "unknown_rule",
            LogicFailure::GoalDoesNotUnify => "goal_does_not_unify",
            LogicFailure::GoalIsBareVariable => "goal_is_bare_variable",
            LogicFailure::RuleBodyNotDischarged { .. } => "rule_body_not_discharged",
            LogicFailure::NegatedGoalProvable => "negated_goal_provable",
            LogicFailure::NegationSearchTruncated => "negation_search_truncated",
            LogicFailure::UnknownPrior(_) => "unknown_prior",
            LogicFailure::UnknownContribution(_) => "unknown_contribution",
            LogicFailure::UnknownJointContribution(_) => "unknown_joint_contribution",
            LogicFailure::UnknownPredicateContribution(_) => "unknown_predicate_contribution",
            LogicFailure::EvidenceNotObservable => "evidence_not_observable",
            LogicFailure::EvidenceDiffers => "evidence_differs",
            LogicFailure::EvidenceProofFailed => "evidence_proof_failed",
            LogicFailure::LogitDiffers { .. } => "logit_differs",
            LogicFailure::SlotNotObserved(_) => "slot_not_observed",
            LogicFailure::ThresholdNotEvaluable => "threshold_not_evaluable",
            LogicFailure::PredicatePrecisionLoss { .. } => "predicate_precision_loss",
            LogicFailure::PredicateOperandsDiffer => "predicate_operands_differ",
            LogicFailure::PredicateDoesNotHold { .. } => "predicate_does_not_hold",
        },
    };
    format!("\"{tag}\"")
}

fn computation_json(status: &ComputationStatus) -> String {
    match status {
        ComputationStatus::ReChecked => "{\"status\":\"rechecked\"}".to_string(),
        ComputationStatus::Unverifiable(why) => {
            format!("{{\"status\":\"unverifiable\",\"why\":\"{}\"}}", esc(why))
        }
        ComputationStatus::Failed(failure) => {
            let detail = match failure {
                ComputationFailure::PlanUnavailable => "\"why\":\"plan_unavailable\"".to_string(),
                ComputationFailure::ArtifactDoesNotMatchPlan => {
                    "\"why\":\"artifact_does_not_match_plan\"".to_string()
                }
                ComputationFailure::ScopeUnavailable => "\"why\":\"scope_unavailable\"".to_string(),
                ComputationFailure::EvaluationFailed(error) => format!(
                    "\"why\":\"evaluation_failed\",\"detail\":\"{}\"",
                    payload(&format!("{error:?}"))
                ),
                ComputationFailure::ValueDiffers {
                    recorded,
                    recomputed,
                } => {
                    if sensitive_input() {
                        "\"why\":\"value_differs\"".to_string()
                    } else {
                        format!(
                            "\"why\":\"value_differs\",\"recorded\":{},\"recomputed\":{}",
                            jnum(*recorded),
                            jnum(*recomputed)
                        )
                    }
                }
                ComputationFailure::ExactValueDiffers => {
                    "\"why\":\"exact_value_differs\"".to_string()
                }
                ComputationFailure::DimensionDiffers => "\"why\":\"dimension_differs\"".to_string(),
                ComputationFailure::TreeDiffers => "\"why\":\"tree_differs\"".to_string(),
                ComputationFailure::ReferencedDerivedDiffers(name) => format!(
                    "\"why\":\"referenced_derived_differs\",\"derived\":\"{}\"",
                    payload(name)
                ),
            };
            format!("{{\"status\":\"failed\",{detail}}}")
        }
    }
}

/// Render a quote verdict.
///
/// `byte_len` is always reported alongside a verified span. §E.3 declines to
/// impose a minimum span length — any threshold would be false precision — so
/// the honest alternative is to *show* the length and let a reviewer judge
/// whether a nine-byte "verified" quote is really carrying the claim.
fn quote_json(status: &QuoteStatus) -> String {
    match status {
        QuoteStatus::Verified {
            byte_offset,
            byte_len,
        } => format!(
            "{{\"status\":\"verified\",\"byte_offset\":{byte_offset},\"byte_len\":{byte_len}}}"
        ),
        QuoteStatus::QuoteMissing(miss) => {
            let (why, extra) = match miss {
                QuoteMiss::BlankSpan => ("blank_span", String::new()),
                QuoteMiss::RangeOutOfBounds {
                    byte_offset,
                    byte_len,
                    snapshot_len,
                } => (
                    "range_out_of_bounds",
                    format!(",\"byte_offset\":{byte_offset},\"byte_len\":{byte_len},\"snapshot_len\":{snapshot_len}"),
                ),
                QuoteMiss::NotACharBoundary {
                    byte_offset,
                    byte_len,
                } => (
                    "not_a_char_boundary",
                    format!(",\"byte_offset\":{byte_offset},\"byte_len\":{byte_len}"),
                ),
                QuoteMiss::TextDiffers {
                    byte_offset,
                    byte_len,
                } => (
                    "text_differs",
                    format!(",\"byte_offset\":{byte_offset},\"byte_len\":{byte_len}"),
                ),
            };
            format!("{{\"status\":\"quote_missing\",\"why\":\"{why}\"{extra}}}")
        }
        QuoteStatus::Unverified(reason) => {
            let why = match reason {
                UnverifiedReason::Unmigrated => "unmigrated",
                UnverifiedReason::NoSnapshotPinned => "no_snapshot_pinned",
                UnverifiedReason::SnapshotUnavailable => "snapshot_unavailable",
                UnverifiedReason::NoByteOffset => "no_byte_offset",
                UnverifiedReason::NoProvenance => "no_provenance",
            };
            format!("{{\"status\":\"unverified\",\"why\":\"{why}\"}}")
        }
        QuoteStatus::SourceDrifted => "{\"status\":\"source_drifted\"}".to_string(),
        QuoteStatus::SourceUnreachable => "{\"status\":\"source_unreachable\"}".to_string(),
        QuoteStatus::NotApplicable => "{\"status\":\"not_applicable\"}".to_string(),
    }
}

/// Keep expanded replay detail bounded while retaining proof and quote verdicts.
const TRACE_DETAIL_BYTES: usize = 1024 * 1024;

struct TraceDetailBudget(usize);

impl TraceDetailBudget {
    fn render(&mut self, detail: impl FnOnce() -> String) -> String {
        if sensitive_input() {
            return "null".to_string();
        }
        const OMITTED: &str = "{\"omitted\":\"report_budget\"}";
        if self.0 == 0 {
            return OMITTED.to_string();
        }
        let detail = detail();
        if detail.len() > self.0 {
            self.0 = 0;
            return OMITTED.to_string();
        }
        self.0 -= detail.len();
        detail
    }
}

/// Preview the primary citation. The separate step verdict can also depend
/// on evidence beyond the primary quote.
fn citation_json(provenance: Option<&Provenance>) -> String {
    let Some(p) = provenance else {
        return "null".to_string();
    };
    let locator = p.locator.as_deref().map_or_else(
        || "null".to_string(),
        |locator| format!("\"{}\"", payload(locator)),
    );
    let snapshot = p.snapshot.as_ref().map_or_else(
        || "null".to_string(),
        |hash| format!("\"{}\"", hash.as_hex()),
    );
    let quote = p.quote.text().map_or_else(
        || "null".to_string(),
        |text| {
            let offset = p
                .quote
                .byte_offset()
                .map_or_else(|| "null".to_string(), |offset| offset.to_string());
            format!(
                "{{\"text\":\"{}\",\"byte_offset\":{offset},\"byte_len\":{}}}",
                payload(text),
                text.len()
            )
        },
    );
    format!(
        "{{\"source\":\"{}\",\"locator\":{locator},\"snapshot\":{snapshot},\"quote\":{quote}}}",
        payload(&p.source)
    )
}

fn step_json(
    s: &StepVerification,
    step: &ProofStep,
    kb: &KnowledgeBase,
    detail_budget: &mut TraceDetailBudget,
) -> String {
    use DerivationOrigin::*;
    let (clause_id, provenance) = match &step.origin {
        FromFact(id) => (Some(id.0), kb.find_fact_by_id(*id).map(|f| &f.provenance)),
        FromRule(id) => (Some(id.0), kb.find_rule_by_id(*id).map(|r| &r.provenance)),
        FromPrior { clause_id, .. } => (
            Some(clause_id.0),
            kb.prior_for(&step.goal)
                .filter(|p| p.id == *clause_id)
                .map(|p| &p.provenance),
        ),
        FromContribution { clause_id, .. } => (
            Some(clause_id.0),
            kb.contributions_for(&step.goal)
                .into_iter()
                .find(|c| c.id == *clause_id)
                .map(|c| &c.provenance),
        ),
        FromJointContribution { clause_id, .. } => (
            Some(clause_id.0),
            kb.joint_contributions_for(&step.goal)
                .into_iter()
                .find(|c| c.id == *clause_id)
                .map(|c| &c.provenance),
        ),
        FromPredicateContribution { clause_id, .. } => (
            Some(clause_id.0),
            kb.predicate_contributions_for(&step.goal)
                .into_iter()
                .find(|c| c.id == *clause_id)
                .map(|c| &c.provenance),
        ),
        FromNegation { .. } => (None, None),
    };
    let mut details = String::new();
    if let Some(id) = clause_id {
        details.push_str(&format!(
            ",\"clause_id\":{id},\"citation\":{}",
            detail_budget.render(|| citation_json(provenance))
        ));
    }
    if let FromPredicateContribution {
        slot,
        op,
        observed,
        observed_exact,
        threshold,
        threshold_exact,
        observation_fact_id,
        logit_delta,
        ..
    } = &step.origin
    {
        let predicate = detail_budget.render(|| {
            let input = match observation_fact_id {
                Some(id) => format!(
                    "\"fact_id\":{},\"citation\":{}",
                    id.0,
                    citation_json(kb.fact(*id).map(|f| &f.provenance))
                ),
                None => match kb.derived_bindings().iter().rposition(|d| d.name == *slot) {
                    Some(index) => format!("\"computation_index\":{index}"),
                    None => "\"computation_index\":null".to_string(),
                },
            };
            format!(
                "{{\"slot\":\"{}\",\"op\":\"{}\",\"observed\":{}{},\"threshold\":{}{},\"logit_delta\":{},{input}}}",
                payload(slot),
                esc(op.symbol()),
                jnum(*observed),
                exact_operand_json("observed", observed_exact),
                jnum(*threshold),
                exact_operand_json("threshold", threshold_exact),
                jnum(*logit_delta)
            )
        });
        details.push_str(&format!(",\"predicate\":{predicate}"));
    }
    format!(
        "{{\"index\":{},\"depth\":{},\"kind\":\"{}\",\"goal\":\"{}\",\"logic\":{},\"quote\":{}{details}}}",
        s.index,
        s.depth,
        esc(s.kind),
        payload(&s.goal.to_string()),
        logic_json(&s.logic),
        quote_json(&s.quote)
    )
}

fn derived_json(
    report: &DerivedVerification,
    derived: &Derived,
    kb: &KnowledgeBase,
    detail_budget: &mut TraceDetailBudget,
) -> String {
    let derivation = detail_budget.render(|| derivation_tree_json(&derived.tree, None));
    let formula_citations = report
        .formula_sources
        .iter()
        .map(|p| detail_budget.render(|| citation_json(Some(p))))
        .collect::<Vec<_>>()
        .join(",");
    let formulas = report
        .formula_quotes
        .iter()
        .map(quote_json)
        .collect::<Vec<_>>()
        .join(",");
    let inputs = report
        .input_quotes
        .iter()
        .map(|input| {
            format!(
                "{{\"fact_id\":{},\"quote\":{},\"citation\":{}}}",
                input.fact_id.0,
                quote_json(&input.quote),
                detail_budget
                    .render(|| citation_json(kb.fact(input.fact_id).map(|f| &f.provenance)))
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"name\":\"{}\",\"query_answer\":{},\"passed\":{},\"fully_verified\":{},\"computation\":{},\"formula_quotes\":[{}],\"formula_citations\":[{formula_citations}],\"input_quotes\":[{}],\"derivation\":{derivation}}}",
        payload(&report.name),
        report.is_query_answer,
        report.passed(),
        report.fully_verified(),
        computation_json(&report.computation),
        formulas,
        inputs
    )
}

// ---------------------------------------------------------------------------
// What this tool does not check
// ---------------------------------------------------------------------------

/// Name every construct in the program whose result the CLI would report but
/// this tool never re-runs. Any entry makes the run unverified (§E.5.1).
///
/// ```text
///   constraints            symbol / constrain / solve / check / optimize
///   formula_abstention:<name>  a formula was withheld; its `requires` guard
///                          is not re-evaluated
///   state_machine:<name>   the CLI runs the machine; nothing here replays it
///   lookup:<mode>:<table>  range / interpolated / nearest rows are selected
///                          and blended in the CLI, not in the engine
/// ```
fn unchecked_constructs(lowered: &LoweredProgram) -> Vec<String> {
    let mut unchecked = Vec::new();
    if !lowered.constraints.is_empty() {
        unchecked.push("constraints".to_string());
    }
    for machine in &lowered.state_machines {
        unchecked.push(format!("state_machine:{}", machine.name));
    }
    for abstention in &lowered.formula_abstentions {
        unchecked.push(format!("formula_abstention:{}", abstention.name));
    }
    for lookup in &lowered.range_lookups {
        unchecked.push(format!("lookup:{}:{}", lookup.mode, lookup.table));
    }
    unchecked
}

// ---------------------------------------------------------------------------
// Defeasible precedence
// ---------------------------------------------------------------------------

/// `query` with its last argument replaced by the variable `rival`.
///
/// A `functional` predicate conflicts on its last argument, so asking only for
/// `dose(high)` never meets the rival `dose(low)` that may defeat it. Widening
/// that one position brings the rivals into view. The caller passes the same
/// `rival` for every query, so equal widenings compare equal.
fn widen_last_argument(query: &Term, rival: &LogicVar) -> Term {
    match query {
        Term::Compound { functor, args } if !args.is_empty() => {
            let mut args = args.clone();
            if let Some(last) = args.last_mut() {
                *last = Term::Var(rival.clone());
            }
            Term::Compound {
                functor: functor.clone(),
                args,
            }
        }
        _ => query.clone(),
    }
}

/// An answer to a query that does not simply govern.
#[derive(Clone)]
struct Overruled {
    answer: Term,
    status: &'static str,
    defeated_by: Option<Term>,
}

/// Most answers a widened search may return before precedence is left
/// undecided. Resolving a conflict group costs on the order of the square of
/// its size, and the program chooses the size.
const MAX_PRECEDENCE_PROOFS: usize = 256;

/// Clause attempts and term nodes all of one run's precedence searches may
/// examine together. These searches are the verifier's own, wider than what the
/// program asked, so without a cap a cheap program can be made to search for
/// hours.
const PRECEDENCE_WORK: u64 = 5_000_000;
/// Proof steps and bound term nodes one search may hold in memory.
const PRECEDENCE_KEPT: u64 = 2_000_000;
/// Largest goal or answer, in term nodes, a precedence search will build.
const PRECEDENCE_TERM_NODES: usize = 10_000;

/// One resolution per widened query, so many queries over one conflict group
/// resolve it once.
///
/// Entries are matched with `Term` equality, the same notion the engine uses to
/// form conflict groups. A printed form would not do: `1` and `1.0` look alike
/// and are different groups.
struct PrecedenceCache {
    /// What is left of [`PRECEDENCE_WORK`].
    work: u64,
    /// The context order, derived once for the whole run.
    order: ContextOrder,
    rival: LogicVar,
    groups: Vec<(Term, Option<Vec<Overruled>>)>,
}

impl PrecedenceCache {
    fn new() -> Self {
        Self {
            work: PRECEDENCE_WORK,
            order: ContextOrder::default(),
            rival: LogicVar::fresh(Some("Rival")),
            groups: Vec::new(),
        }
    }
}

/// Which answers to `query` are defeated or in unresolved conflict (ADJ73).
///
/// Their derivations are still sound steps, so they are labelled rather than
/// failed. Only a `functional` predicate can have rivals, so every other query
/// is answered with an empty list without searching. `None` means the status is
/// unknown: the widened search stopped early or returned more than
/// [`MAX_PRECEDENCE_PROOFS`]. Only the query's own answers are examined; a
/// defeated conclusion used as a premise deeper inside a proof is not detected.
fn overruled_answers(
    query: &Term,
    kb: &KnowledgeBase,
    cache: &mut PrecedenceCache,
) -> Option<Vec<Overruled>> {
    if !kb.is_functional(query) {
        return Some(Vec::new());
    }
    let widened = widen_last_argument(query, &cache.rival);
    let index = match cache.groups.iter().position(|(key, _)| *key == widened) {
        Some(index) => index,
        None => {
            let resolved = resolve_group(&widened, kb, &mut cache.work, &mut cache.order);
            cache.groups.push((widened, resolved));
            cache.groups.len() - 1
        }
    };
    let asked = |answer: &Term| unify(query, answer, &Substitution::empty()).is_some();
    cache.groups[index]
        .1
        .as_ref()
        .map(|all| all.iter().filter(|o| asked(&o.answer)).cloned().collect())
}

/// Every answer to `widened` that does not simply govern, or `None` when a
/// search stopped early (its own or the context order's) or the group is too
/// large to resolve. `work` is the run's remaining search allowance.
fn resolve_group(
    widened: &Term,
    kb: &KnowledgeBase,
    work: &mut u64,
    order: &mut ContextOrder,
) -> Option<Vec<Overruled>> {
    let mut budget = SearchBudget {
        work: *work,
        kept: PRECEDENCE_KEPT,
        max_term_nodes: PRECEDENCE_TERM_NODES,
    };
    let resolved =
        enumerate_governing_within(widened, kb, &mut budget, order, MAX_PRECEDENCE_PROOFS);
    *work = budget.work;
    let answers = resolved?.answers;
    Some(
        answers
            .into_iter()
            .filter_map(|a| {
                let (status, defeated_by) = match a.status {
                    GovernStatus::Governing => return None,
                    GovernStatus::Defeated { by } => ("defeated", Some(by)),
                    GovernStatus::ConflictPeer => ("conflict", None),
                };
                Some(Overruled {
                    answer: a.term,
                    status,
                    defeated_by,
                })
            })
            .collect(),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EvidenceOutcome {
    Observed,
    NotObserved,
    GaveUp,
}

/// What searching for one evidence term comes to, within `budget`.
fn evidence_outcome(term: &Term, kb: &KnowledgeBase, budget: &mut SearchBudget) -> EvidenceOutcome {
    if kb.evidence_search_truncated(term, budget) {
        EvidenceOutcome::GaveUp
    } else if kb.observed_evidence(term).is_some() {
        // The unbounded call is safe here: the bounded one just finished.
        EvidenceOutcome::Observed
    } else {
        EvidenceOutcome::NotObserved
    }
}

#[derive(Default)]
struct Totals {
    steps: usize,
    rechecked: usize,
    quotes_verified: usize,
    /// Quotes that could not be checked (no pin, no snapshot, no offset).
    /// They do not fail the run, so they are counted where a reader sees them.
    quotes_unverified: usize,
    proofs: usize,
    proofs_fully_verified: usize,
    computations: usize,
    computations_rechecked: usize,
    computations_fully_verified: usize,
    query_computations: usize,
    query_computations_fully_verified: usize,
}

impl Totals {
    fn absorb(&mut self, report: &TraceVerification) {
        self.proofs += 1;
        if report.fully_verified() {
            self.proofs_fully_verified += 1;
        }
        for s in &report.steps {
            self.steps += 1;
            if matches!(s.logic, LogicStatus::ReChecked) {
                self.rechecked += 1;
            }
            if matches!(s.quote, QuoteStatus::Verified { .. }) {
                self.quotes_verified += 1;
            }
            if matches!(s.quote, QuoteStatus::Unverified(_)) {
                self.quotes_unverified += 1;
            }
        }
    }

    fn absorb_derived(&mut self, report: &DerivedVerification) {
        self.computations += 1;
        if matches!(report.computation, ComputationStatus::ReChecked) {
            self.computations_rechecked += 1;
        }
        if report.fully_verified() {
            self.computations_fully_verified += 1;
        }
        if report.is_query_answer {
            self.query_computations += 1;
            if report.fully_verified() {
                self.query_computations_fully_verified += 1;
            }
        }
        self.quotes_verified += report
            .formula_quotes
            .iter()
            .filter(|quote| matches!(quote, QuoteStatus::Verified { .. }))
            .count();
        self.quotes_verified += report
            .input_quotes
            .iter()
            .filter(|input| matches!(input.quote, QuoteStatus::Verified { .. }))
            .count();
        self.quotes_unverified += report
            .formula_quotes
            .iter()
            .chain(report.input_quotes.iter().map(|input| &input.quote))
            .filter(|quote| matches!(quote, QuoteStatus::Unverified(_)))
            .count();
    }
}

fn main() -> ExitCode {
    let spec = load_spec_from_str(SPEC).expect("internal: invalid CLI spec");
    let parser = Parser::new(spec);
    // Not `args()`: that panics on an argument that is not UTF-8.
    let parsed = utf8_args(
        std::env::args_os().enumerate().map(|(position, arg)| {
            arg.into_string()
                .map_err(|bad| (position, bad.to_string_lossy().into_owned()))
        }),
    ).and_then(|argv| parser.parse(&argv));
    let result = match parsed {
        // `print!` would panic if the reader has closed the pipe (`--help | head`).
        Ok(ParserOutput::Help(h)) => {
            return ExitCode::from(write_output(&mut std::io::stdout(), &h.text));
        }
        Ok(ParserOutput::Version(v)) => {
            let line = format!("{}\n", v.version);
            return ExitCode::from(write_output(&mut std::io::stdout(), &line));
        }
        Ok(ParserOutput::Parse(r)) => r,
        Err(e) => {
            eprintln!("{}", e);
            return ExitCode::from(2);
        }
    };

    let path = result
        .arguments
        .get("program")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let store: Box<dyn SnapshotStore> = match result.flags.get("snapshots").and_then(|v| v.as_str())
    {
        Some(dir) => Box::new(DirSnapshots {
            root: PathBuf::from(dir),
            cache: RefCell::new(HashMap::new()),
            texts: RefCell::new(HashMap::new()),
        }),
        None => Box::new(EmptyStore),
    };

    let root_id = match fs::canonicalize(path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("adj-verify: cannot read {}: {}", path, e);
            return ExitCode::from(2);
        }
    };
    let Some(root_dir) = root_id.parent().map(|d| d.to_path_buf()) else {
        eprintln!("adj-verify: {} has no parent directory", path);
        return ExitCode::from(2);
    };
    let provider = FsProvider { root: root_dir };
    let lowered = match compile_with_imports(
        &root_id.to_string_lossy(),
        &provider,
        ImportLimits::default(),
    ) {
        Ok(l) => l,
        Err(e) => {
            // Through `payload`, not `esc`: a lowering error embeds
            // program-derived strings (an undefined term, a failed computation's
            // detail), which on a sensitive run can be the same chart text every
            // other echo in this binary redacts.
            println!("{{\"error\":\"{}\"}}", payload(&format!("{:?}", e)));
            return ExitCode::from(1);
        }
    };

    // Both reasoning paths are re-checked. `enumerate_all` covers the SLD side
    // (recall, rules, tables, negation); `differential` covers likelihood-ratio
    // aggregation. Verifying only one would leave half the trail unexamined
    // while the report said "verified".
    let mut per_query: Vec<String> = Vec::new();
    let mut detail_budget = TraceDetailBudget(TRACE_DETAIL_BYTES);
    let mut totals = Totals::default();
    let mut first_failure: Option<String> = None;

    let mut record = |pass: &str, query: &str, proofs: &[Proof], totals: &mut Totals| {
        let mut proof_blobs: Vec<String> = Vec::new();
        for proof in proofs {
            let report = verify_proof(proof, &lowered.kb, store.as_ref());
            totals.absorb(&report);
            if first_failure.is_none() {
                if let Some(f) = report.first_failure() {
                    first_failure = Some(format!(
                        "{{\"pass\":\"{}\",\"query\":\"{}\",\"index\":{},\"kind\":\"{}\",\"logic\":{},\"quote\":{}}}",
                        esc(pass),
                        query_echo(query),
                        f.index,
                        esc(f.kind),
                        logic_json(&f.logic),
                        quote_json(&f.quote)
                    ));
                }
            }
            let steps: Vec<String> = report
                .steps
                .iter()
                .map(|step| {
                    step_json(
                        step,
                        &proof.steps[step.index],
                        &lowered.kb,
                        &mut detail_budget,
                    )
                })
                .collect();
            proof_blobs.push(format!(
                "{{\"passed\":{},\"fully_verified\":{},\"steps\":[{}]}}",
                report.passed(),
                report.fully_verified(),
                steps.join(",")
            ));
        }
        per_query.push(format!(
            "{{\"pass\":\"{}\",\"query\":\"{}\",\"proofs\":[{}]}}",
            esc(pass),
            query_echo(query),
            proof_blobs.join(",")
        ));
    };

    // A truncated search is NOT an examined program. `enumerate_all` reports
    // when it hit the resolver's depth cap, and a run that gave up found zero
    // proofs for a reason that has nothing to do with the program being sound.
    // Letting that exit 0 would hand a green CI gate to any input crafted to
    // make the search bail — the same "I stopped looking" / "there is none"
    // conflation the negation re-check treats as a hard failure.
    let mut truncated_queries: Vec<String> = Vec::new();
    // Queries for which at least one proof step was found to re-check, in
    // either pass. A query outside this list had nothing verified about it.
    let mut covered: Vec<Term> = Vec::new();
    for q in &lowered.queries {
        let text = format!("{}", q);
        let dag = enumerate_all(q, &lowered.kb);
        if dag.truncated {
            truncated_queries.push(format!("\"{}\"", query_echo(&text)));
        }
        if dag.proofs.iter().any(|proof| !proof.steps.is_empty()) {
            covered.push(q.clone());
        }
        record("sld", &text, &dag.proofs, &mut totals);
    }

    // Match the CLI's recall routing. The SLD pass already checked those
    // queries. The differential only replays the remaining hypotheses.
    let hypotheses: Vec<_> = lowered
        .queries
        .iter()
        .enumerate()
        .filter(|(index, _)| !query_uses_recall(&lowered, *index))
        .map(|(_, query)| query.clone())
        .collect();
    let diff = differential(&hypotheses, &lowered.kb);
    for r in &diff.ranked {
        let text = format!("{}", r.hypothesis);
        if r.result
            .dag
            .proofs
            .iter()
            .any(|proof| !proof.steps.is_empty())
        {
            covered.push(r.hypothesis.clone());
        }
        record("lr", &text, &r.result.dag.proofs, &mut totals);
    }

    // LR aggregation carries on past a gate it could not evaluate and treats
    // evidence whose search gave up as not observed. Either way the posterior
    // was computed without something the program says bears on it.
    let mut skipped: Vec<String> = Vec::new();
    let mut searched: HashMap<String, EvidenceOutcome> = HashMap::new();
    let mut evidence_work = PRECEDENCE_WORK;
    for r in &diff.ranked {
        for warning in &r.result.warnings {
            if let LrAggregateWarning::PredicatePrecisionLoss { slot, .. }
            | LrAggregateWarning::PredicateEvaluationError { slot, .. } = warning
            {
                skipped.push(format!("evaluation:{slot}"));
            }
        }
        for (group, terms) in lowered.kb.lr_evidence_groups(&r.hypothesis) {
            for term in terms {
                let observed = *searched.entry(format!("{term:?}")).or_insert_with(|| {
                    let mut budget = SearchBudget {
                        work: evidence_work,
                        kept: PRECEDENCE_KEPT,
                        max_term_nodes: PRECEDENCE_TERM_NODES,
                    };
                    let outcome = evidence_outcome(&term, &lowered.kb, &mut budget);
                    evidence_work = budget.work;
                    outcome
                });
                if observed == EvidenceOutcome::GaveUp {
                    let entry = format!("evidence:{term}");
                    if !skipped.contains(&entry) {
                        skipped.push(entry);
                    }
                }
                let stop = match group {
                    EvidenceGroup::All => false,
                    EvidenceGroup::UntilUnobserved => observed != EvidenceOutcome::Observed,
                    EvidenceGroup::UntilObserved => observed == EvidenceOutcome::Observed,
                };
                if stop {
                    break;
                }
            }
        }
    }

    // Formula queries do not produce SLD proofs: their evidence is a CPU
    // derivation tree plus the formula and input provenance carried by the
    // resulting binding. Re-check that independent channel explicitly so a
    // formula-only program can become fully verified without inventing a fake
    // logic proof, and so tampered arithmetic localizes to the computed value.
    let mut computation_blobs: Vec<String> = Vec::new();
    for derived in lowered.kb.derived_bindings() {
        let report = verify_derived(derived, &lowered.kb, store.as_ref());
        totals.absorb_derived(&report);
        if first_failure.is_none() && !report.passed() {
            first_failure = Some(match &report.computation {
                status if !matches!(status, ComputationStatus::ReChecked) => format!(
                    "{{\"pass\":\"computation\",\"name\":\"{}\",\"computation\":{}}}",
                    payload(&report.name),
                    computation_json(&report.computation)
                ),
                _ if report
                    .formula_quotes
                    .iter()
                    .any(|quote| matches!(quote, QuoteStatus::QuoteMissing(_))) =>
                {
                    let quote = report
                        .formula_quotes
                        .iter()
                        .find(|quote| matches!(quote, QuoteStatus::QuoteMissing(_)))
                        .expect("a failed formula quote is present");
                    format!(
                        "{{\"pass\":\"formula_quote\",\"name\":\"{}\",\"quote\":{}}}",
                        payload(&report.name),
                        quote_json(quote)
                    )
                }
                _ => {
                    let input = report
                        .input_quotes
                        .iter()
                        .find(|input| matches!(input.quote, QuoteStatus::QuoteMissing(_)))
                        .expect("a failed derived report has a localized failure");
                    format!(
                        "{{\"pass\":\"input_quote\",\"name\":\"{}\",\"fact_id\":{},\"quote\":{}}}",
                        payload(&report.name),
                        input.fact_id.0,
                        quote_json(&input.quote)
                    )
                }
            });
        }
        computation_blobs.push(derived_json(
            &report,
            derived,
            &lowered.kb,
            &mut detail_budget,
        ));
    }

    // NUM-6 audit-exactness re-check (ADJ-NUMERIC-SUBSTRATE §4.3, §6, §7). The SLD
    // and LR passes above re-derive the *logic*; the compute derivation trees carry
    // the *arithmetic*, and every `round_to`/`round_sig`/`to_scientific`/`to_percent`/
    // `to_currency` narrowing recorded a rounded number (and boundary string) that a
    // confidently-wrong or since-edited artifact prints just as fluently. Here that
    // testimony becomes evidence: for every `let`-bound derived value we walk its tree
    // and re-round / re-format each narrowing's recorded EXACT source under the recorded
    // spec/mode (`recheck_narrowings`), confirming the recorded result and rendering
    // reproduce. A `Mismatch` is a hard failure — the same "valid-looking number from an
    // invented rounding" class the negation and logit re-checks guard against on their
    // own paths.
    let mut narrowing_blobs: Vec<String> = Vec::new();
    let mut narrowings_rechecked = 0usize;
    let mut narrowings_unverifiable = 0usize;
    let mut narrowings_mismatched = 0usize;
    for d in lowered.kb.derived_bindings() {
        let checks = recheck_narrowings(&d.tree);
        if checks.is_empty() {
            continue;
        }
        let mut check_blobs: Vec<String> = Vec::new();
        for (depth, check) in &checks {
            let blob = match check {
                NarrowingCheck::ReChecked => {
                    narrowings_rechecked += 1;
                    format!("{{\"depth\":{depth},\"status\":\"rechecked\"}}")
                }
                NarrowingCheck::Unverifiable => {
                    narrowings_unverifiable += 1;
                    format!("{{\"depth\":{depth},\"status\":\"unverifiable\"}}")
                }
                NarrowingCheck::Mismatch {
                    why,
                    recorded,
                    recomputed,
                } => {
                    narrowings_mismatched += 1;
                    if first_failure.is_none() {
                        first_failure = Some(format!(
                            "{{\"pass\":\"narrowing\",\"name\":\"{}\",\"depth\":{},\"why\":\"{}\",\"recorded\":\"{}\",\"recomputed\":\"{}\"}}",
                            payload(&d.name),
                            depth,
                            esc(why),
                            payload(recorded),
                            payload(recomputed),
                        ));
                    }
                    format!(
                        "{{\"depth\":{},\"status\":\"mismatch\",\"why\":\"{}\",\"recorded\":\"{}\",\"recomputed\":\"{}\"}}",
                        depth,
                        esc(why),
                        payload(recorded),
                        payload(recomputed),
                    )
                }
                // A non-narrowing verdict never appears here — `recheck_narrowings`
                // only returns entries for actual narrowing nodes.
                NarrowingCheck::NotANarrowing => continue,
            };
            check_blobs.push(blob);
        }
        narrowing_blobs.push(format!(
            "{{\"name\":\"{}\",\"checks\":[{}]}}",
            payload(&d.name),
            check_blobs.join(",")
        ));
    }

    // Audit every observed fact's quote. Proof steps and computations check the
    // facts they name, but some readers leave no name behind: a symbolic solve
    // folds its inputs into literals, and a gate's threshold or a formula's
    // `requires` guard reads values no step records. A fabricated span anywhere
    // fails the run; an unconfirmed one withholds `fully_verified`.
    let mut unconfirmed_facts = 0usize;
    for fact in lowered.kb.all_facts() {
        match verify_quote(&fact.provenance, store.as_ref()) {
            QuoteStatus::Verified { .. } => {}
            QuoteStatus::QuoteMissing(miss) => {
                if first_failure.is_none() {
                    first_failure = Some(format!(
                        "{{\"pass\":\"fact_quote\",\"fact_id\":{},\"quote\":{}}}",
                        fact.id.0,
                        quote_json(&QuoteStatus::QuoteMissing(miss))
                    ));
                }
            }
            _ => unconfirmed_facts += 1,
        }
    }

    // Formulas on a gate's right-hand side set the threshold, and only their
    // citations reach the proof. Their own quotes are audited here.
    let mut unconfirmed_formulas = 0usize;
    for source in &lowered.gate_formula_sources {
        match verify_quote(source, store.as_ref()) {
            QuoteStatus::Verified { .. } => {}
            missing @ QuoteStatus::QuoteMissing(_) => {
                if first_failure.is_none() {
                    first_failure = Some(format!(
                        "{{\"pass\":\"formula_quote\",\"quote\":{}}}",
                        quote_json(&missing)
                    ));
                }
            }
            _ => unconfirmed_formulas += 1,
        }
    }

    // Label defeated and conflicting answers, and collect what was not checked.
    let mut unchecked = unchecked_constructs(&lowered);
    unchecked.append(&mut skipped);
    let mut precedence: Vec<String> = Vec::new();
    let mut defeated_answers = 0usize;
    let mut conflicting_answers = 0usize;
    let mut groups = PrecedenceCache::new();
    for query in &lowered.queries {
        let text = format!("{query}");
        let Some(overruled) = overruled_answers(query, &lowered.kb, &mut groups) else {
            unchecked.push(format!("precedence:{text}"));
            continue;
        };
        for o in overruled {
            if o.defeated_by.is_some() {
                defeated_answers += 1;
            } else {
                conflicting_answers += 1;
            }
            let by = o
                .defeated_by
                .map(|by| format!(",\"defeated_by\":\"{}\"", payload(&format!("{by}"))))
                .unwrap_or_default();
            precedence.push(format!(
                "{{\"query\":\"{}\",\"answer\":\"{}\",\"status\":\"{}\"{}}}",
                query_echo(&text),
                payload(&format!("{}", o.answer)),
                o.status,
                by
            ));
        }
    }

    // An empty recall result can accompany other verified work after a
    // completed search. An unsupported differential query fails the verdict.
    let unproven: Vec<_> = lowered
        .queries
        .iter()
        .enumerate()
        .filter(|(_, query)| !covered.contains(query))
        // `let q = …` followed by `? q` asks for a computation, which was
        // replayed above; it has no proof step of its own. A name that also has
        // likelihood clauses is a hypothesis, and gets no such exemption.
        .filter(|(_, query)| {
            let asked = format!("{query}");
            let hypothesis = lowered.kb.prior_for(query).is_some()
                || lowered.kb.participates_in_lr_aggregation(query)
                || !lowered.kb.predicate_contributions_for(query).is_empty();
            hypothesis
                || !lowered
                    .kb
                    .derived_bindings()
                    .iter()
                    .any(|d| d.name == asked)
        })
        .collect();
    let unproven_hypothesis = unproven
        .iter()
        .any(|(index, _)| !query_uses_recall(&lowered, *index));
    let unproven: Vec<String> = unproven
        .iter()
        .map(|(_, query)| format!("\"{}\"", query_echo(&format!("{query}"))))
        .collect();

    // §E.5.1: the first reason that applies. A run is `verified` only when none
    // does. A found failure outranks an incomplete check.
    let reason = if narrowings_mismatched > 0 {
        Some("narrowing_mismatch")
    } else if first_failure.is_some() {
        Some("step_failed")
    } else if !truncated_queries.is_empty() {
        Some("truncated_search")
    } else if !unchecked.is_empty() {
        Some("unchecked_constructs")
    } else if totals.steps == 0 && totals.computations == 0 {
        Some("nothing_checked")
    } else if unproven_hypothesis {
        Some("unproven_query")
    } else {
        None
    };
    let verified = reason.is_none();
    let reason_json = reason.map_or_else(|| "null".to_string(), |r| format!("\"{r}\""));
    let unchecked_json = unchecked
        .iter()
        .map(|u| format!("\"{}\"", payload(u)))
        .collect::<Vec<_>>()
        .join(",");
    // `fully_verified` is NOT `verified` with extra steps counted. It requires
    // that every proof had its quotes affirmatively confirmed against a pinned
    // snapshot — and that there was something to check at all. An earlier draft
    // computed it from re-execution alone, so a library whose every quote was
    // `unmigrated` reported the system's strongest verdict while no span had
    // been checked. That is the fail-open shape this tool exists to catch, and
    // it is no less wrong for appearing in the tool itself.
    let fully = verified
        && totals.proofs + totals.query_computations > 0
        && (totals.proofs == 0 || totals.proofs_fully_verified == totals.proofs)
        && (totals.computations == 0 || totals.computations_fully_verified == totals.computations)
        && (totals.query_computations == 0
            || totals.query_computations_fully_verified == totals.query_computations)
        && totals.quotes_verified > 0
        && unconfirmed_facts == 0
        && unconfirmed_formulas == 0;
    println!(
        "{{\"verified\":{},\"fully_verified\":{},\"reason\":{},\"unchecked\":[{}],\"unproven_queries\":[{}],\"precedence\":[{}],\"totals\":{{\"proofs\":{},\"proofs_fully_verified\":{},\"steps\":{},\"rechecked\":{},\"quotes_verified\":{},\"quotes_unverified\":{},\"facts_unconfirmed\":{},\"defeated_answers\":{},\"conflicting_answers\":{},\"computations\":{},\"computations_rechecked\":{},\"computations_fully_verified\":{},\"query_computations\":{},\"query_computations_fully_verified\":{},\"narrowings_rechecked\":{},\"narrowings_unverifiable\":{},\"narrowings_mismatched\":{}}},\"truncated_queries\":[{}],\"computations\":[{}],\"narrowings\":[{}],\"first_failure\":{},\"queries\":[{}]}}",
        verified,
        fully,
        reason_json,
        unchecked_json,
        unproven.join(","),
        precedence.join(","),
        totals.proofs,
        totals.proofs_fully_verified,
        totals.steps,
        totals.rechecked,
        totals.quotes_verified,
        totals.quotes_unverified,
        unconfirmed_facts,
        defeated_answers,
        conflicting_answers,
        totals.computations,
        totals.computations_rechecked,
        totals.computations_fully_verified,
        totals.query_computations,
        totals.query_computations_fully_verified,
        narrowings_rechecked,
        narrowings_unverifiable,
        narrowings_mismatched,
        truncated_queries.join(","),
        computation_blobs.join(","),
        narrowing_blobs.join(","),
        first_failure.as_deref().unwrap_or("null"),
        per_query.join(",")
    );

    if verified {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
