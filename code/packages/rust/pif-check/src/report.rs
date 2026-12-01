//! The machine-readable report.
//!
//! Success and failure share one shape of line so a consumer reads one channel:
//!
//! ```text
//!   {"ok":true,"base_environment":"<hex>","environment":"<hex>","allow_list":"checked",
//!    "files":[{"index":0,"role":"prelude","digest":"<hex>","declarations":N,"goals":0}],
//!    "claims":[{"claim":"<id>","theorem":"<name>","recorded_goal_digest":"<hex>"}]}
//!   {"ok":false,"error":"<code>","detail":"..."}
//! ```
//!
//! This is the report of the resolver and the chain. Later parts of PIF-003 (goal digests,
//! footprints, buckets) extend the `claims` entries; fields that need later backlog items
//! print as `"pending"`, never as a guess.

use crate::chain::Loaded;
use crate::claims::ClaimReport;
use crate::control::{ChainEntry, ControlProfile};
use crate::dependency_closure::ClosureSummary;
use crate::digest::Digest;
use crate::error::CheckError;
use crate::goals::CheckedGoal;
use crate::json::Json;
use lean_kernel::Name;
use lean_kernel::NamePart;

/// A name as dotted text for humans. Components are joined with `.`; a numeric component
/// prints as its digits. (The *canonical* spelling, used for digests, is the name CTE.)
pub fn dotted(n: &Name) -> String {
    let parts: Vec<String> = n
        .parts()
        .iter()
        .map(|p| match p {
            NamePart::Str(s) => s.clone(),
            NamePart::Num(k) => k.to_string(),
        })
        .collect();
    parts.join(".")
}

/// The report of a fully loaded chain.
/// What was supplied, for the report.
pub struct Provided {
    pub allow_list: bool,
    pub signoff: bool,
    pub goals_list: bool,
    pub registry: bool,
    /// `"signoff-checked"`, `"allow-listed"` or `"unvetted"`.
    pub base_trust: &'static str,
}

pub fn success_report(
    l: &Loaded,
    p: &Provided,
    claims: &[ClaimReport],
    aggregate: &Digest,
) -> Json {
    let files = l
        .files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            Json::Obj(vec![
                ("index", Json::Num(i as u64)),
                ("role", Json::s(f.role.word())),
                ("digest", Json::s(f.digest.hex())),
                ("declarations", Json::Num(f.decls.len() as u64)),
                ("goals", Json::Num(f.goals.len() as u64)),
            ])
        })
        .collect();
    Json::Obj(vec![
        ("ok", Json::Bool(true)),
        ("pif_version", Json::Num(1)),
        ("logic_version", Json::Num(1)),
        ("base_environment", Json::s(l.base_environment.hex())),
        ("environment", Json::s(l.environment.hex())),
        ("base_trust", Json::s(p.base_trust)),
        (
            "allow_list",
            Json::s(if p.allow_list {
                "checked"
            } else {
                "not-provided"
            }),
        ),
        // The sign-off's goal digests and aggregate are compared from PIF-003b on; until then
        // the report says so rather than claiming a check.
        (
            "signoff",
            Json::Obj(vec![
                ("provided", Json::Bool(p.signoff)),
                (
                    "base_environment",
                    Json::s(if p.signoff { "checked" } else { "absent" }),
                ),
                (
                    "goals",
                    Json::s(if p.signoff { "checked" } else { "absent" }),
                ),
                (
                    "aggregate",
                    Json::s(if p.signoff { "checked" } else { "absent" }),
                ),
            ]),
        ),
        (
            "goals_list",
            Json::s(if p.goals_list {
                "checked"
            } else {
                "not-provided"
            }),
        ),
        ("goals_sha256", Json::s(aggregate.hex())),
        // The aggregate is *verified* only when a sign-off supplied one to compare with.
        ("goals_sha256_verified", Json::Bool(p.signoff)),
        (
            "registry",
            Json::s(if p.registry {
                "checked"
            } else {
                "not-provided"
            }),
        ),
        ("files", Json::Arr(files)),
        (
            "claims",
            Json::Arr(claims.iter().map(|c| c.json(l)).collect()),
        ),
    ])
}

/// Inputs for the explicitly non-authoritative control-binding diagnostic.
pub struct ControlBindingDiagnostic<'a> {
    pub raw_control_digests: [Digest; 4],
    pub profile: ControlProfile,
    pub caller_chain: &'a [ChainEntry],
    pub base: &'a [ChainEntry],
    pub loaded: &'a Loaded,
    pub goals: &'a [CheckedGoal],
    pub goals_sha256: Digest,
}

/// Render a control-binding diagnostic only after every requested comparison succeeded.
///
/// This intentionally omits certificate, signer, authorization, and rung fields. The rules
/// digest records raw identity only; it does not say the rules were parsed or applied.
pub fn control_binding_diagnostic(input: ControlBindingDiagnostic<'_>) -> Json {
    control_binding_diagnostic_with_closure(input, None)
}

pub(crate) fn control_binding_diagnostic_with_closure(
    input: ControlBindingDiagnostic<'_>,
    dependency_closure: Option<&ClosureSummary>,
) -> Json {
    let [chain_digest, signoff_digest, rules_digest, goals_digest] = input.raw_control_digests;
    let role_rows = |entries: &[ChainEntry]| {
        Json::Arr(
            entries
                .iter()
                .map(|entry| {
                    Json::Obj(vec![
                        ("role", Json::s(entry.role.word())),
                        ("digest", Json::s(entry.digest.hex())),
                    ])
                })
                .collect(),
        )
    };
    let goal_rows = input
        .goals
        .iter()
        .map(|goal| {
            Json::Obj(vec![
                ("claim", Json::s(&goal.claim_id)),
                ("theorem", Json::s(dotted(&goal.theorem))),
                ("goal_type_sha256", Json::s(goal.digest.hex())),
                ("independent_goal_list", Json::s("matched")),
            ])
        })
        .collect();
    let mut fields = vec![
        ("ok", Json::Bool(true)),
        ("kind", Json::s("control-binding-diagnostic")),
        ("classification", Json::s("diagnostic-only")),
        ("base_trust", Json::s("signoff-checked")),
        (
            "raw_control_sha256",
            Json::Obj(vec![
                ("chain", Json::s(chain_digest.hex())),
                ("signoff_observation", Json::s(signoff_digest.hex())),
                ("rules", Json::s(rules_digest.hex())),
                ("goals", Json::s(goals_digest.hex())),
            ]),
        ),
        ("profile", Json::s(input.profile.word())),
        ("base_roles", role_rows(input.base)),
        ("chain_roles", role_rows(input.caller_chain)),
        (
            "base_environment",
            Json::s(input.loaded.base_environment.hex()),
        ),
        ("environment", Json::s(input.loaded.environment.hex())),
        ("rules_identity", Json::s("raw-bytes-matched")),
        ("rules_semantics", Json::s("not-evaluated")),
        ("goals", Json::Arr(goal_rows)),
        ("goals_sha256", Json::s(input.goals_sha256.hex())),
        ("pif_check", Json::s("passed")),
    ];
    if let Some(closure) = dependency_closure {
        fields.push(("dependency_closure", closure_json(closure)));
    }
    Json::Obj(fields)
}

fn closure_json(summary: &ClosureSummary) -> Json {
    let files = summary
        .files
        .iter()
        .map(|file| {
            let [axiom, definition, theorem, opaque, inductive, constructor, recursor] =
                file.counts;
            Json::Obj(vec![
                ("index", Json::Num(file.file_index as u64)),
                ("role", Json::s(file.role)),
                ("digest", Json::s(&file.digest)),
                (
                    "counts",
                    Json::Obj(vec![
                        ("axiom", Json::Num(axiom)),
                        ("definition", Json::Num(definition)),
                        ("theorem", Json::Num(theorem)),
                        ("opaque", Json::Num(opaque)),
                        ("inductive", Json::Num(inductive)),
                        ("constructor", Json::Num(constructor)),
                        ("recursor", Json::Num(recursor)),
                    ]),
                ),
            ])
        })
        .collect();
    Json::Obj(vec![
        ("scope", Json::s("dependency-closure-diagnostic")),
        ("claim", Json::s(&summary.claim_id)),
        ("cardinality", Json::Num(summary.cardinality as u64)),
        ("files", Json::Arr(files)),
    ])
}

/// The report of a refusal.
pub fn error_report(e: &CheckError) -> Json {
    Json::Obj(vec![
        ("ok", Json::Bool(false)),
        ("error", Json::s(e.code())),
        ("detail", Json::s(e.detail())),
    ])
}
