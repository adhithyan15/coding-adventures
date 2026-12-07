//! # Assurance Report Model & Serialization (VER01 / VER00 §9.1)
//!
//! Represents and serializes the complete machine-readable `assurance_report.json`.

#![deny(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

use crate::json::JsonValue;
use crate::matrix::WeaknessRow;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilitiesSummary {
    pub declared: Vec<String>,
    pub analyzer: String,
    pub certificate: String,
    pub new_since_last_release: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropertyEvidence {
    pub cases: u64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExhaustiveEvidence {
    pub cases: u64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuzzEvidence {
    pub iterations: u64,
    pub status: String,
}

/// One assumption a claim no longer relies on, with the evidence that
/// discharged it (VER13 section 4.6).  Checked by rules AC-3 and AC-6..AC-9.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DischargedAssumption {
    /// Canonical catalogue id.
    pub id: String,
    /// Rung (`R0+`..`R4`) at which the evidence discharges it.
    pub rung: String,
    /// The stack the evidence is about; must equal the claim's stack (AC-7).
    pub stack: String,
    /// Manifest ids of the discharging evidence (AC-3).
    pub evidence: Vec<String>,
    /// For per-run evidence: the pinned build tuple (AC-9); empty otherwise.
    pub pinned: BTreeMap<String, String>,
    /// For per-run evidence: `for build <artefact_sha256>` (AC-9); empty otherwise.
    pub scope: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProofEvidence {
    pub label: String,
    /// Catalogue ids the label still rests on, sorted (VER13 section 5.3).
    pub assumptions: Vec<String>,
    pub certificate: String,
    /// `"trivial-miter"` when any backing certificate is a collapsed miter (the
    /// proof is valid but vacuous at the SAT level), `"miter"` otherwise.
    /// Absent in legacy reports (parsed as `""`).
    pub certificate_kind: String,
    /// Which artefact the guarantee describes (`host-rustc`, `owned-rv32i`).
    pub stack: String,
    /// Ladder rung of the claim (`R0` = WIR self-composition today).
    pub rung: String,
    /// Assumptions removed by checked evidence (empty until AS-002).
    pub discharged: Vec<DischargedAssumption>,
    /// How many listed assumptions sit at each layer (derived, VER13 4.6).
    pub remaining_by_layer: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimEvidence {
    pub id: String,
    pub symbol: String,
    pub example: String,
    pub property: PropertyEvidence,
    /// Bounded-exhaustive suites (VER04h section 3); absent in legacy reports.
    pub exhaustive: Option<ExhaustiveEvidence>,
    pub fuzz: Option<FuzzEvidence>,
    pub proof: Option<ProofEvidence>,
    /// Manifest ids of every test and proof backing this claim.
    pub evidence: Vec<String>,
}

/// Evidence for a pure Warrant model lemma. These rows are visible diagnostics
/// and never enter subject claims, operation counts, or assurance rungs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelLemmaEvidence {
    pub id: String,
    pub name: String,
    pub cases: u64,
    pub discarded: u64,
    pub admitted: u64,
    pub verdict: String,
}

/// One checked Warrant operation's aggregate observation for one registered
/// positive test. Optional field groups are present only for the features the
/// source declares; within a present group, zero is an observed value and is
/// never represented by omission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationObservation {
    pub test_id: String,
    pub op: String,
    pub calls_attempted: u64,
    pub calls_completed: u64,
    pub host_unreachable: u64,
    pub worker_entered: Option<u64>,
    pub heap_measurements: Option<u64>,
    /// `None` means the heap feature is absent; `Some(None)` means it was
    /// declared but no valid peak was finalized; `Some(Some(0))` is a real
    /// measured zero-byte peak.
    pub max_peak: Option<Option<u64>>,
    pub heap_bound_checks: Option<u64>,
    pub heap_bound_violations: Option<u64>,
    pub post_outside_refinement: Option<u64>,
    pub post_refinement_unavailable: Option<u64>,
    pub post_rows: Option<Vec<PostRowObservation>>,
    pub output_checks: Option<u64>,
    pub output_passed: Option<u64>,
    pub output_violations: Option<u64>,
    pub output_unevaluable: Option<u64>,
    pub monitor_failures: Vec<MonitorFailure>,
}

/// A source-pinned by-value state-role observation for one positive test point.
/// `closure_row` is `None` for init roles and `Some(None)` for a step role with
/// no recognized source row; the inner `None` is serialized as JSON null.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateRoleObservation {
    pub test_id: String,
    pub op: String,
    pub role: String,
    pub role_inv: String,
    pub state_type: String,
    pub calls_attempted: u64,
    pub calls_completed: u64,
    pub closure_row: Option<Option<u64>>,
    pub closure_row_sha256: Option<String>,
    pub post_outside_refinement: Option<u64>,
    pub post_refinement_unavailable: Option<u64>,
    pub closure_reached: Option<u64>,
    pub closure_satisfied: Option<u64>,
    pub closure_violated: Option<u64>,
    pub closure_unevaluable: Option<u64>,
    pub closure_not_reached: Option<u64>,
    pub true_antecedent_satisfied: Option<u64>,
    pub init_example: Option<String>,
    pub init_example_sha256: Option<String>,
    pub init_config_sha256: Option<String>,
    pub init_config_type: Option<String>,
    pub init_no_argument: Option<bool>,
    pub init_admitted_completed: Option<u64>,
}

/// A report-derived E8a status for one source role. The optional identity group
/// is source-derived; `closure` is step-only and `init` is init-only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateRoleSummary {
    pub op: String,
    pub role: String,
    pub role_inv: String,
    pub state_type: String,
    pub closure_row: Option<Option<u64>>,
    pub closure_row_sha256: Option<String>,
    pub init_example: Option<String>,
    pub init_example_sha256: Option<String>,
    pub init_config_sha256: Option<String>,
    pub init_config_type: Option<String>,
    pub init_no_argument: Option<bool>,
    pub closure: Option<String>,
    pub init: Option<String>,
}

/// Exact checked inputs that give meaning to the by-value role arrays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateRoleContext {
    pub spec_sha256: String,
    pub source_sha256: String,
    pub bindings_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostRowObservation {
    pub row: u64,
    pub satisfied: u64,
    pub violated: u64,
    pub unevaluable: u64,
    pub not_reached: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorFailure {
    pub call_index: u64,
    pub kind: String,
    pub row: Option<u64>,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RungsSummary {
    pub e0: String,
    pub e1: String,
    pub e2: String,
    pub e3: String,
    pub e4: String,
    pub e5: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputedExemption {
    pub id: String,
    pub kind: String,
    pub cwe: u32,
    pub approved: bool,
    pub rationale: String,
    pub evidence: Vec<String>,
    /// The catalogue ids the exemption is derived from (VER13 section 3.9,
    /// rule AC-13): an exemption is a record *about* assumptions, never a
    /// silent extra one.
    pub assumptions: Vec<String>,
}

/// The pin of the catalogue files a report was generated against (VER13
/// section 5.3).  `--check` fails when any digest differs from the files on
/// disk (AC-14, `CatalogueDrift`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogueRef {
    pub schema: String,
    pub path: String,
    pub sha256: String,
    pub evidence_kinds_sha256: String,
    pub non_claims_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssuranceReport {
    pub package: String,
    pub version: String,
    pub commit: String,
    /// The name of the audit profile the report was generated under
    /// (`assurance-profile.json`, `name`), recorded so that `--check` can hold the report to it.
    /// It is emitted as one string field, so the JSON stays deterministic and byte-stable.
    pub profile: String,
    /// SHA-256 (hex) of the exact bytes of the profile file the report was generated from,
    /// bound like `spec_sha256`: `--check` recomputes it, so an edited profile is refused.
    pub profile_sha256: String,
    /// The pinned assumption catalogue (VER13 section 5.3).
    pub catalogue: CatalogueRef,
    /// Report-scope assumptions: catalogue entries about the weakness matrix,
    /// the capability evidence and the verdict (`applies_to.claims` of
    /// `weakness-row`, `capability`, `report`), which no single claim owns.
    pub assumptions: Vec<String>,
    pub closure: Vec<String>,
    pub capabilities: CapabilitiesSummary,
    pub weaknesses: Vec<WeaknessRow>,
    pub claims: Vec<ClaimEvidence>,
    /// Model-only Warrant claims, serialized only when nonempty for legacy
    /// report stability.
    pub model_lemmas: Vec<ModelLemmaEvidence>,
    /// Mixed WX-H/WX-G monitor telemetry, present only for source declarations
    /// that activate both profiles. Empty in legacy, single-feature reports.
    pub operation_observations: Option<Vec<OperationObservation>>,
    /// By-value state-role telemetry and its source-derived E8a summaries.
    /// Both are absent for roleless reports to preserve their legacy shape.
    pub state_role_observations: Option<Vec<StateRoleObservation>>,
    pub state_role_summaries: Option<Vec<StateRoleSummary>>,
    pub state_role_context: Option<StateRoleContext>,
    pub rungs: RungsSummary,
    /// One rung per language lane the consumer registry lists (VER04i 8.3).
    /// Isolated from every Rust-only field of the report, and never part of
    /// the verdict.
    pub lanes: Vec<crate::lane_report::LaneRung>,
    pub public_symbols_without_claims: Vec<String>,
    pub exemptions: Vec<ComputedExemption>,
    pub verdict: String,
}

#[derive(Debug)]
pub enum ReportError {
    JsonParse(String),
    Validation(String),
}

impl fmt::Display for ReportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReportError::JsonParse(e) => write!(f, "Report JSON parse error: {e}"),
            ReportError::Validation(e) => write!(f, "Report validation error: {e}"),
        }
    }
}

impl std::error::Error for ReportError {}

impl AssuranceReport {
    pub fn to_json_value(&self) -> JsonValue {
        let mut map = BTreeMap::new();
        map.insert("package".into(), JsonValue::String(self.package.clone()));
        map.insert("version".into(), JsonValue::String(self.version.clone()));
        map.insert("commit".into(), JsonValue::String(self.commit.clone()));
        map.insert("profile".into(), JsonValue::String(self.profile.clone()));
        map.insert(
            "profile_sha256".into(),
            JsonValue::String(self.profile_sha256.clone()),
        );

        let mut cat = BTreeMap::new();
        cat.insert(
            "schema".into(),
            JsonValue::String(self.catalogue.schema.clone()),
        );
        cat.insert(
            "path".into(),
            JsonValue::String(self.catalogue.path.clone()),
        );
        cat.insert(
            "sha256".into(),
            JsonValue::String(self.catalogue.sha256.clone()),
        );
        cat.insert(
            "evidence_kinds_sha256".into(),
            JsonValue::String(self.catalogue.evidence_kinds_sha256.clone()),
        );
        cat.insert(
            "non_claims_sha256".into(),
            JsonValue::String(self.catalogue.non_claims_sha256.clone()),
        );
        map.insert("catalogue".into(), JsonValue::Object(cat));
        map.insert("assumptions".into(), strings(&self.assumptions));

        let closure_arr = self
            .closure
            .iter()
            .map(|s| JsonValue::String(s.clone()))
            .collect();
        map.insert("closure".into(), JsonValue::Array(closure_arr));

        // Capabilities
        let mut cap_map = BTreeMap::new();
        let dec_arr = self
            .capabilities
            .declared
            .iter()
            .map(|s| JsonValue::String(s.clone()))
            .collect();
        cap_map.insert("declared".into(), JsonValue::Array(dec_arr));
        cap_map.insert(
            "analyzer".into(),
            JsonValue::String(self.capabilities.analyzer.clone()),
        );
        cap_map.insert(
            "certificate".into(),
            JsonValue::String(self.capabilities.certificate.clone()),
        );
        let new_arr = self
            .capabilities
            .new_since_last_release
            .iter()
            .map(|s| JsonValue::String(s.clone()))
            .collect();
        cap_map.insert("new_since_last_release".into(), JsonValue::Array(new_arr));
        map.insert("capabilities".into(), JsonValue::Object(cap_map));

        // Weaknesses
        let weak_arr = self.weaknesses.iter().map(|w| w.to_json_value()).collect();
        map.insert("weaknesses".into(), JsonValue::Array(weak_arr));

        // Claims
        let mut claims_arr = Vec::new();
        for c in &self.claims {
            let mut c_map = BTreeMap::new();
            c_map.insert("id".into(), JsonValue::String(c.id.clone()));
            c_map.insert("symbol".into(), JsonValue::String(c.symbol.clone()));
            c_map.insert("example".into(), JsonValue::String(c.example.clone()));

            let mut prop_map = BTreeMap::new();
            prop_map.insert("cases".into(), JsonValue::from_u64(c.property.cases));
            prop_map.insert(
                "status".into(),
                JsonValue::String(c.property.status.clone()),
            );
            c_map.insert("property".into(), JsonValue::Object(prop_map));

            if let Some(ex) = &c.exhaustive {
                let mut e_map = BTreeMap::new();
                e_map.insert("cases".into(), JsonValue::from_u64(ex.cases));
                e_map.insert("status".into(), JsonValue::String(ex.status.clone()));
                c_map.insert("exhaustive".into(), JsonValue::Object(e_map));
            }
            c_map.insert(
                "evidence".into(),
                JsonValue::Array(
                    c.evidence
                        .iter()
                        .map(|e| JsonValue::String(e.clone()))
                        .collect(),
                ),
            );

            if let Some(fuzz) = &c.fuzz {
                let mut f_map = BTreeMap::new();
                f_map.insert("iterations".into(), JsonValue::from_u64(fuzz.iterations));
                f_map.insert("status".into(), JsonValue::String(fuzz.status.clone()));
                c_map.insert("fuzz".into(), JsonValue::Object(f_map));
            } else {
                c_map.insert("fuzz".into(), JsonValue::Null);
            }

            if let Some(proof) = &c.proof {
                let mut p_map = BTreeMap::new();
                p_map.insert("label".into(), JsonValue::String(proof.label.clone()));
                let assump_arr = proof
                    .assumptions
                    .iter()
                    .map(|a| JsonValue::String(a.clone()))
                    .collect();
                p_map.insert("assumptions".into(), JsonValue::Array(assump_arr));
                p_map.insert(
                    "certificate".into(),
                    JsonValue::String(proof.certificate.clone()),
                );
                p_map.insert(
                    "certificate_kind".into(),
                    JsonValue::String(proof.certificate_kind.clone()),
                );
                p_map.insert("stack".into(), JsonValue::String(proof.stack.clone()));
                p_map.insert("rung".into(), JsonValue::String(proof.rung.clone()));
                p_map.insert(
                    "discharged".into(),
                    JsonValue::Array(proof.discharged.iter().map(discharged_to_json).collect()),
                );
                p_map.insert(
                    "remaining_by_layer".into(),
                    JsonValue::Object(
                        proof
                            .remaining_by_layer
                            .iter()
                            .map(|(k, v)| (k.clone(), JsonValue::from_u64(*v)))
                            .collect(),
                    ),
                );
                c_map.insert("proof".into(), JsonValue::Object(p_map));
            } else {
                c_map.insert("proof".into(), JsonValue::Null);
            }

            claims_arr.push(JsonValue::Object(c_map));
        }
        map.insert("claims".into(), JsonValue::Array(claims_arr));

        if !self.model_lemmas.is_empty() {
            let rows = self
                .model_lemmas
                .iter()
                .map(|lemma| {
                    let mut row = BTreeMap::new();
                    row.insert("id".into(), JsonValue::String(lemma.id.clone()));
                    row.insert("name".into(), JsonValue::String(lemma.name.clone()));
                    row.insert("cases".into(), JsonValue::from_u64(lemma.cases));
                    row.insert("discarded".into(), JsonValue::from_u64(lemma.discarded));
                    row.insert("admitted".into(), JsonValue::from_u64(lemma.admitted));
                    row.insert("verdict".into(), JsonValue::String(lemma.verdict.clone()));
                    JsonValue::Object(row)
                })
                .collect();
            map.insert("model_lemmas".into(), JsonValue::Array(rows));
        }

        if let Some(observations) = &self.operation_observations {
            map.insert(
                "operation_observations".into(),
                JsonValue::Array(
                    observations
                        .iter()
                        .map(|observation| observation_to_json(observation, true))
                        .collect(),
                ),
            );
        }

        if let Some(observations) = &self.state_role_observations {
            map.insert(
                "state_role_observations".into(),
                JsonValue::Array(
                    observations
                        .iter()
                        .map(|observation| state_role_observation_to_json(observation, true))
                        .collect(),
                ),
            );
        }
        if let Some(summaries) = &self.state_role_summaries {
            map.insert(
                "state_role_summaries".into(),
                JsonValue::Array(summaries.iter().map(state_role_summary_to_json).collect()),
            );
        }
        if let Some(context) = &self.state_role_context {
            map.insert(
                "state_role_context".into(),
                JsonValue::Object(BTreeMap::from([
                    (
                        "spec_sha256".into(),
                        JsonValue::String(context.spec_sha256.clone()),
                    ),
                    (
                        "source_sha256".into(),
                        JsonValue::String(context.source_sha256.clone()),
                    ),
                    (
                        "bindings_sha256".into(),
                        JsonValue::String(context.bindings_sha256.clone()),
                    ),
                ])),
            );
        }

        // Rungs
        let mut r_map = BTreeMap::new();
        r_map.insert("E0".into(), JsonValue::String(self.rungs.e0.clone()));
        r_map.insert("E1".into(), JsonValue::String(self.rungs.e1.clone()));
        r_map.insert("E2".into(), JsonValue::String(self.rungs.e2.clone()));
        r_map.insert("E3".into(), JsonValue::String(self.rungs.e3.clone()));
        r_map.insert("E4".into(), JsonValue::String(self.rungs.e4.clone()));
        r_map.insert("E5".into(), JsonValue::String(self.rungs.e5.clone()));
        map.insert("rungs".into(), JsonValue::Object(r_map));

        // Lane rungs (WD-004b2): one per registered language lane.
        map.insert(
            "lanes".into(),
            crate::lane_report::lanes_to_json(&self.lanes),
        );

        // Public symbols without claims
        let sym_arr = self
            .public_symbols_without_claims
            .iter()
            .map(|s| JsonValue::String(s.clone()))
            .collect();
        map.insert(
            "public_symbols_without_claims".into(),
            JsonValue::Array(sym_arr),
        );

        // Exemptions
        let mut ex_arr = Vec::new();
        for ex in &self.exemptions {
            let mut ex_map = BTreeMap::new();
            ex_map.insert("id".into(), JsonValue::String(ex.id.clone()));
            ex_map.insert("kind".into(), JsonValue::String(ex.kind.clone()));
            ex_map.insert("cwe".into(), JsonValue::Number(ex.cwe as f64));
            ex_map.insert("approved".into(), JsonValue::Bool(ex.approved));
            ex_map.insert("rationale".into(), JsonValue::String(ex.rationale.clone()));
            let ev_arr = ex
                .evidence
                .iter()
                .map(|e| JsonValue::String(e.clone()))
                .collect();
            ex_map.insert("evidence".into(), JsonValue::Array(ev_arr));
            ex_map.insert("assumptions".into(), strings(&ex.assumptions));
            ex_arr.push(JsonValue::Object(ex_map));
        }
        map.insert("exemptions".into(), JsonValue::Array(ex_arr));

        map.insert("verdict".into(), JsonValue::String(self.verdict.clone()));

        JsonValue::Object(map)
    }

    pub fn to_json_string(&self) -> String {
        self.to_json_value().to_pretty_string(2)
    }

    /// Serialize for the CLI writer, refusing output that its `--check` reader
    /// would reject under the shared 16 MiB manifest/report byte budget. The
    /// newline written by the CLI is included in the size check.
    pub fn to_json_string_bounded(&self) -> Result<String, ReportError> {
        let json = self.to_json_string();
        if json.len().saturating_add(1) > crate::evidence::MAX_MANIFEST_BYTES as usize {
            return Err(ReportError::Validation(format!(
                "serialized assurance report exceeds the {} byte report limit",
                crate::evidence::MAX_MANIFEST_BYTES
            )));
        }
        Ok(json)
    }

    pub fn from_json_str(s: &str) -> Result<Self, ReportError> {
        let val = JsonValue::parse(s).map_err(ReportError::JsonParse)?;
        Self::from_json_value(&val)
    }

    pub fn from_json_value(val: &JsonValue) -> Result<Self, ReportError> {
        let obj = val
            .as_object()
            .ok_or_else(|| ReportError::Validation("root must be a JSON object".into()))?;

        let package = obj
            .get("package")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ReportError::Validation("missing 'package'".into()))?
            .to_string();

        let version = obj
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("0.1.0")
            .to_string();

        let commit = obj
            .get("commit")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        // The profile is required: a report that does not say which profile it was generated
        // under cannot be held to it, so it is refused rather than read as `comparison`.
        let profile: String = obj
            .get("profile")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                ReportError::Validation(
                    "missing 'profile' (the audit profile the report was generated under)".into(),
                )
            })?
            .to_string();
        let profile_sha256: String = obj
            .get("profile_sha256")
            .and_then(|v| v.as_str())
            .filter(|h| h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
            .ok_or_else(|| {
                ReportError::Validation(
                    "missing or malformed 'profile_sha256' (64 lowercase hex digits: the digest of assurance-profile.json)".into(),
                )
            })?
            .to_string();

        // The catalogue pin and the report-scope assumptions are required:
        // a report without them predates VER13 and cannot be checked against
        // the catalogue, so it is refused rather than read as "no assumptions".
        let cat_obj = obj
            .get("catalogue")
            .and_then(|v| v.as_object())
            .ok_or_else(|| {
                ReportError::Validation("missing 'catalogue' object (VER13 section 5.3)".into())
            })?;
        exact_keys(
            cat_obj,
            &[
                "schema",
                "path",
                "sha256",
                "evidence_kinds_sha256",
                "non_claims_sha256",
            ],
            "catalogue",
        )?;
        let cat_text = |k: &str| -> Result<String, ReportError> {
            cat_obj
                .get(k)
                .and_then(|v| v.as_str())
                .map(String::from)
                .ok_or_else(|| ReportError::Validation(format!("catalogue.{k} must be a string")))
        };
        let catalogue = CatalogueRef {
            schema: cat_text("schema")?,
            path: cat_text("path")?,
            sha256: cat_text("sha256")?,
            evidence_kinds_sha256: cat_text("evidence_kinds_sha256")?,
            non_claims_sha256: cat_text("non_claims_sha256")?,
        };
        let assumptions = strict_strings(obj.get("assumptions"), "assumptions")?;

        let closure = obj
            .get("closure")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        let cap_obj = obj
            .get("capabilities")
            .and_then(|v| v.as_object())
            .ok_or_else(|| ReportError::Validation("missing 'capabilities'".into()))?;

        let declared = cap_obj
            .get("declared")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        let analyzer = cap_obj
            .get("analyzer")
            .and_then(|v| v.as_str())
            .unwrap_or("pass")
            .to_string();

        let certificate = cap_obj
            .get("certificate")
            .and_then(|v| v.as_str())
            .unwrap_or("proved")
            .to_string();

        let new_since_last_release = cap_obj
            .get("new_since_last_release")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        let capabilities = CapabilitiesSummary {
            declared,
            analyzer,
            certificate,
            new_since_last_release,
        };

        let weak_arr = obj
            .get("weaknesses")
            .and_then(|v| v.as_array())
            .ok_or_else(|| ReportError::Validation("missing 'weaknesses'".into()))?;

        let mut weaknesses = Vec::with_capacity(weak_arr.len());
        for w_val in weak_arr {
            weaknesses.push(WeaknessRow::from_json_value(w_val).map_err(ReportError::Validation)?);
        }

        let claims_arr = obj
            .get("claims")
            .and_then(|v| v.as_array())
            .ok_or_else(|| ReportError::Validation("missing 'claims'".into()))?;

        let mut claims = Vec::with_capacity(claims_arr.len());
        for c_val in claims_arr {
            let c_obj = c_val
                .as_object()
                .ok_or_else(|| ReportError::Validation("claim must be an object".into()))?;

            let id = c_obj
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            let symbol = c_obj
                .get("symbol")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            let example = c_obj
                .get("example")
                .and_then(|v| v.as_str())
                .unwrap_or("pass")
                .to_string();

            let prop_obj = c_obj
                .get("property")
                .and_then(|v| v.as_object())
                .ok_or_else(|| ReportError::Validation("claim missing 'property'".into()))?;

            let prop_cases = report_count(prop_obj.get("cases"), "property.cases")?;

            let prop_status = prop_obj
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("pass")
                .to_string();

            let property = PropertyEvidence {
                cases: prop_cases,
                status: prop_status,
            };

            let exhaustive = if let Some(e) = c_obj.get("exhaustive").and_then(|v| v.as_object()) {
                Some(ExhaustiveEvidence {
                    cases: report_count(e.get("cases"), "exhaustive.cases")?,
                    status: e
                        .get("status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                })
            } else {
                None
            };
            let evidence: Vec<String> = c_obj
                .get("evidence")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();

            let fuzz = if let Some(f_obj) = c_obj.get("fuzz").and_then(|v| v.as_object()) {
                let iters = report_count(f_obj.get("iterations"), "fuzz.iterations")?;
                let status = f_obj
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("pass")
                    .to_string();
                Some(FuzzEvidence {
                    iterations: iters,
                    status,
                })
            } else {
                None
            };

            let proof = if let Some(p_obj) = c_obj.get("proof").and_then(|v| v.as_object()) {
                let label = p_obj
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or("proved")
                    .to_string();
                // Strict: a missing or mistyped list is an error, never "no
                // assumptions" (an empty list is still rejected by AC-2).
                let assumptions = strict_strings(p_obj.get("assumptions"), "proof.assumptions")?;
                let stack = strict_text(p_obj.get("stack"), "proof.stack")?;
                let rung = strict_text(p_obj.get("rung"), "proof.rung")?;
                let discharged = match p_obj.get("discharged").and_then(|v| v.as_array()) {
                    Some(items) if items.len() <= MAX_REPORT_LIST => items
                        .iter()
                        .map(discharged_from_json)
                        .collect::<Result<Vec<_>, _>>()?,
                    _ => {
                        return Err(ReportError::Validation(
                            "proof.discharged must be a list of at most 4096 objects".into(),
                        ));
                    }
                };
                let remaining_by_layer = match p_obj
                    .get("remaining_by_layer")
                    .and_then(|v| v.as_object())
                {
                    Some(m) => {
                        let mut out = BTreeMap::new();
                        for (k, v) in m {
                            let n =
                                report_count(Some(v), &format!("proof.remaining_by_layer.{k}"))?;
                            out.insert(k.clone(), n);
                        }
                        out
                    }
                    None => {
                        return Err(ReportError::Validation(
                            "proof.remaining_by_layer must be an object".into(),
                        ));
                    }
                };
                let cert = p_obj
                    .get("certificate")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let certificate_kind = p_obj
                    .get("certificate_kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                Some(ProofEvidence {
                    label,
                    assumptions,
                    certificate: cert,
                    certificate_kind,
                    stack,
                    rung,
                    discharged,
                    remaining_by_layer,
                })
            } else {
                None
            };

            claims.push(ClaimEvidence {
                id,
                symbol,
                example,
                property,
                exhaustive,
                fuzz,
                proof,
                evidence,
            });
        }

        let model_lemmas = match obj.get("model_lemmas") {
            None => Vec::new(),
            Some(value) => value
                .as_array()
                .filter(|items| items.len() <= MAX_REPORT_LIST)
                .ok_or_else(|| {
                    ReportError::Validation(format!(
                        "'model_lemmas' must be a list of at most {MAX_REPORT_LIST} rows"
                    ))
                })?
                .iter()
                .map(|item| {
                    let row = item.as_object().ok_or_else(|| {
                        ReportError::Validation("model lemma must be an object".into())
                    })?;
                    let text = |key: &str| {
                        row.get(key)
                            .and_then(|v| v.as_str())
                            .map(str::to_string)
                            .ok_or_else(|| {
                                ReportError::Validation(format!("model lemma missing '{key}'"))
                            })
                    };
                    let cases = required_report_count(row.get("cases"), "model_lemmas.cases")?;
                    let discarded =
                        required_report_count(row.get("discarded"), "model_lemmas.discarded")?;
                    let admitted =
                        required_report_count(row.get("admitted"), "model_lemmas.admitted")?;
                    Ok(ModelLemmaEvidence {
                        id: text("id")?,
                        name: text("name")?,
                        cases,
                        discarded,
                        admitted,
                        verdict: text("verdict")?,
                    })
                })
                .collect::<Result<Vec<_>, ReportError>>()?,
        };

        let operation_observations = match obj.get("operation_observations") {
            None => None,
            Some(value) => Some(
                value
                    .as_array()
                    .filter(|items| items.len() <= MAX_OPERATION_OBSERVATIONS)
                    .ok_or_else(|| {
                        ReportError::Validation(format!(
                        "'operation_observations' must be a list of at most {MAX_OPERATION_OBSERVATIONS} rows"
                    ))
                    })?
                    .iter()
                    .map(|item| observation_from_json(item, true))
                    .collect::<Result<Vec<_>, ReportError>>()?,
            ),
        };

        let state_role_observations = match obj.get("state_role_observations") {
            None => None,
            Some(value) => Some(
                value
                    .as_array()
                    .filter(|items| items.len() <= MAX_OPERATION_OBSERVATIONS)
                    .ok_or_else(|| {
                        ReportError::Validation(format!(
                            "'state_role_observations' must be a list of at most {MAX_OPERATION_OBSERVATIONS} rows"
                        ))
                    })?
                    .iter()
                    .map(|item| state_role_observation_from_json(item, true))
                    .collect::<Result<Vec<_>, ReportError>>()?,
            ),
        };
        let state_role_summaries = match obj.get("state_role_summaries") {
            None => None,
            Some(value) => Some(
                value
                    .as_array()
                    .filter(|items| items.len() <= MAX_REPORT_LIST)
                    .ok_or_else(|| {
                        ReportError::Validation(format!(
                            "'state_role_summaries' must be a list of at most {MAX_REPORT_LIST} rows"
                        ))
                    })?
                    .iter()
                    .map(state_role_summary_from_json)
                    .collect::<Result<Vec<_>, ReportError>>()?,
            ),
        };
        let state_role_context = obj
            .get("state_role_context")
            .map(state_role_context_from_json)
            .transpose()?;
        let has_role_observations = state_role_observations.is_some();
        let has_role_summaries = state_role_summaries.is_some();
        let has_role_context = state_role_context.is_some();
        if has_role_observations != has_role_summaries || has_role_observations != has_role_context
        {
            return Err(ReportError::Validation(
                "state-role observations, summaries, and context must be present together".into(),
            ));
        }

        let r_obj = obj
            .get("rungs")
            .and_then(|v| v.as_object())
            .ok_or_else(|| ReportError::Validation("missing 'rungs'".into()))?;

        let e0 = r_obj
            .get("E0")
            .and_then(|v| v.as_str())
            .unwrap_or("pass")
            .to_string();
        let e1 = r_obj
            .get("E1")
            .and_then(|v| v.as_str())
            .unwrap_or("pass")
            .to_string();
        let e2 = r_obj
            .get("E2")
            .and_then(|v| v.as_str())
            .unwrap_or("not-live")
            .to_string();
        let e3 = r_obj
            .get("E3")
            .and_then(|v| v.as_str())
            .unwrap_or("pass")
            .to_string();
        let e4 = r_obj
            .get("E4")
            .and_then(|v| v.as_str())
            .unwrap_or("pass")
            .to_string();
        let e5 = r_obj
            .get("E5")
            .and_then(|v| v.as_str())
            .unwrap_or("pass")
            .to_string();

        let rungs = RungsSummary {
            e0,
            e1,
            e2,
            e3,
            e4,
            e5,
        };

        // Required: a report without `lanes` predates WD-004b2, and stripping the
        // field would hide a lane, so it is refused rather than read as `[]`.
        let lanes = crate::lane_report::lanes_from_json(obj.get("lanes").ok_or_else(|| {
            ReportError::Validation("missing 'lanes' (VER04i section 8.3)".into())
        })?)
        .map_err(|e| ReportError::Validation(format!("lanes: {e}")))?;

        let public_symbols_without_claims = obj
            .get("public_symbols_without_claims")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        let ex_arr = obj
            .get("exemptions")
            .and_then(|v| v.as_array())
            .ok_or_else(|| ReportError::Validation("missing 'exemptions'".into()))?;

        let mut exemptions = Vec::with_capacity(ex_arr.len());
        for ex_val in ex_arr {
            let ex_obj = ex_val
                .as_object()
                .ok_or_else(|| ReportError::Validation("exemption must be an object".into()))?;

            let id = ex_obj
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let kind = ex_obj
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let cwe = ex_obj.get("cwe").and_then(|v| v.as_u32()).unwrap_or(0);
            let approved = ex_obj
                .get("approved")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let rationale = ex_obj
                .get("rationale")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let evidence = ex_obj
                .get("evidence")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();

            let assumptions = strict_strings(ex_obj.get("assumptions"), "exemption.assumptions")?;

            exemptions.push(ComputedExemption {
                id,
                kind,
                cwe,
                approved,
                rationale,
                evidence,
                assumptions,
            });
        }

        let verdict = obj
            .get("verdict")
            .and_then(|v| v.as_str())
            .unwrap_or("report-only")
            .to_string();

        Ok(Self {
            package,
            version,
            commit,
            profile,
            profile_sha256,
            catalogue,
            assumptions,
            closure,
            capabilities,
            weaknesses,
            claims,
            model_lemmas,
            operation_observations,
            state_role_observations,
            state_role_summaries,
            state_role_context,
            rungs,
            lanes,
            public_symbols_without_claims,
            exemptions,
            verdict,
        })
    }
}

// ---------------------------------------------------------------------------
// Strict helpers for the VER13 fields.  The older fields above keep their
// lenient defaults for compatibility; everything the assumption rules read is
// parsed strictly, because a dropped or mistyped id would be a silent drop.
// ---------------------------------------------------------------------------

/// Upper bound on the length of any id list in a report.
pub const MAX_REPORT_LIST: usize = 4096;

/// The report reader is byte-capped at 16 MiB. Observation rows are not id
/// lists: one monitored row is much larger than 64 bytes, so this independent
/// ceiling stays below that input budget while allowing valid flattening across
/// many test suites (including more than 4096 operation rows).
pub const MAX_OPERATION_OBSERVATIONS: usize = (crate::evidence::MAX_MANIFEST_BYTES / 64) as usize;
/// Largest count accepted from a JSON report: the exact-integer limit shared
/// with evidence manifests and JavaScript-number consumers.
const MAX_REPORT_COUNT: u64 = 1 << 53;

/// Parse a present count exactly and keep the historical zero default only for
/// absent optional legacy fields. A present but invalid count is a validation
/// error, so fractions and rounded values cannot silently become zero.
fn report_count(value: Option<&JsonValue>, what: &str) -> Result<u64, ReportError> {
    let Some(value) = value else {
        return Ok(0);
    };
    let count = value
        .as_i64()
        .and_then(|count| u64::try_from(count).ok())
        .filter(|count| *count <= MAX_REPORT_COUNT)
        .ok_or_else(|| {
            ReportError::Validation(format!(
                "{what} must be an integer between 0 and {MAX_REPORT_COUNT}"
            ))
        })?;
    Ok(count)
}

/// Decode a required model-lemma count without the legacy zero default.
fn required_report_count(value: Option<&JsonValue>, what: &str) -> Result<u64, ReportError> {
    let value = value.ok_or_else(|| {
        ReportError::Validation(format!("{what} is required and must be an exact count"))
    })?;
    report_count(Some(value), what)
}

fn strings(items: &[String]) -> JsonValue {
    JsonValue::Array(items.iter().map(|s| JsonValue::String(s.clone())).collect())
}

fn strict_text(v: Option<&JsonValue>, what: &str) -> Result<String, ReportError> {
    v.and_then(|x| x.as_str())
        .map(String::from)
        .ok_or_else(|| ReportError::Validation(format!("{what} must be a string")))
}

/// A list of strings; absence, a non-list, or a non-string item is an error.
fn strict_strings(v: Option<&JsonValue>, what: &str) -> Result<Vec<String>, ReportError> {
    let items = v
        .and_then(|x| x.as_array())
        .ok_or_else(|| ReportError::Validation(format!("{what} must be a list of strings")))?;
    if items.len() > MAX_REPORT_LIST {
        return Err(ReportError::Validation(format!(
            "{what} has more than {MAX_REPORT_LIST} items"
        )));
    }
    items
        .iter()
        .map(|x| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| ReportError::Validation(format!("{what} items must be strings")))
        })
        .collect()
}

fn exact_keys(
    obj: &BTreeMap<String, JsonValue>,
    keys: &[&str],
    what: &str,
) -> Result<(), ReportError> {
    for k in obj.keys() {
        if !keys.contains(&k.as_str()) {
            return Err(ReportError::Validation(format!(
                "{what} has unknown field '{k}'"
            )));
        }
    }
    Ok(())
}

pub(crate) fn observation_to_json(
    value: &OperationObservation,
    include_test_id: bool,
) -> JsonValue {
    let mut m = BTreeMap::new();
    if include_test_id {
        m.insert("test_id".into(), JsonValue::String(value.test_id.clone()));
    }
    m.insert("op".into(), JsonValue::String(value.op.clone()));
    let count = JsonValue::from_u64;
    m.insert("calls_attempted".into(), count(value.calls_attempted));
    m.insert("calls_completed".into(), count(value.calls_completed));
    m.insert("host_unreachable".into(), count(value.host_unreachable));
    for (key, v) in [
        ("worker_entered", value.worker_entered),
        ("heap_measurements", value.heap_measurements),
    ] {
        if let Some(v) = v {
            m.insert(key.into(), count(v));
        }
    }
    if let Some(peak) = value.max_peak {
        m.insert(
            "max_peak".into(),
            peak.map(count).unwrap_or(JsonValue::Null),
        );
    }
    for (key, v) in [
        ("heap_bound_checks", value.heap_bound_checks),
        ("heap_bound_violations", value.heap_bound_violations),
        ("post_outside_refinement", value.post_outside_refinement),
        (
            "post_refinement_unavailable",
            value.post_refinement_unavailable,
        ),
        ("output_checks", value.output_checks),
        ("output_passed", value.output_passed),
        ("output_violations", value.output_violations),
        ("output_unevaluable", value.output_unevaluable),
    ] {
        if let Some(v) = v {
            m.insert(key.into(), count(v));
        }
    }
    if let Some(rows) = &value.post_rows {
        m.insert(
            "post_rows".into(),
            JsonValue::Array(
                rows.iter()
                    .map(|row| {
                        JsonValue::Object(BTreeMap::from([
                            ("row".into(), count(row.row)),
                            ("satisfied".into(), count(row.satisfied)),
                            ("violated".into(), count(row.violated)),
                            ("unevaluable".into(), count(row.unevaluable)),
                            ("not_reached".into(), count(row.not_reached)),
                        ]))
                    })
                    .collect(),
            ),
        );
    }
    m.insert(
        "monitor_failures".into(),
        JsonValue::Array(
            value
                .monitor_failures
                .iter()
                .map(|failure| {
                    let mut f = BTreeMap::from([
                        ("call_index".into(), count(failure.call_index)),
                        ("kind".into(), JsonValue::String(failure.kind.clone())),
                        ("note".into(), JsonValue::String(failure.note.clone())),
                    ]);
                    if let Some(row) = failure.row {
                        f.insert("row".into(), count(row));
                    }
                    JsonValue::Object(f)
                })
                .collect(),
        ),
    );
    JsonValue::Object(m)
}

pub(crate) fn observation_from_json(
    value: &JsonValue,
    require_test_id: bool,
) -> Result<OperationObservation, ReportError> {
    let m = value
        .as_object()
        .ok_or_else(|| ReportError::Validation("operation observation must be an object".into()))?;
    let allowed = [
        "test_id",
        "op",
        "calls_attempted",
        "calls_completed",
        "host_unreachable",
        "worker_entered",
        "heap_measurements",
        "max_peak",
        "heap_bound_checks",
        "heap_bound_violations",
        "post_outside_refinement",
        "post_refinement_unavailable",
        "post_rows",
        "output_checks",
        "output_passed",
        "output_violations",
        "output_unevaluable",
        "monitor_failures",
    ];
    exact_keys(m, &allowed, "operation observation")?;
    if require_test_id && !m.contains_key("test_id") {
        return Err(ReportError::Validation(
            "operation observation is missing 'test_id'".into(),
        ));
    }
    if !require_test_id && m.contains_key("test_id") {
        return Err(ReportError::Validation(
            "manifest operation observation must not have 'test_id'".into(),
        ));
    }
    let text = |key: &str, required: bool| -> Result<String, ReportError> {
        match m.get(key) {
            Some(JsonValue::String(s)) => Ok(s.clone()),
            Some(_) => Err(ReportError::Validation(format!(
                "operation observation.{key} must be a string"
            ))),
            None if required => Err(ReportError::Validation(format!(
                "operation observation is missing '{key}'"
            ))),
            None => Ok(String::new()),
        }
    };
    let count = |key: &str, required: bool| -> Result<Option<u64>, ReportError> {
        match m.get(key) {
            Some(v) => v
                .as_i64()
                .and_then(|n| u64::try_from(n).ok())
                .filter(|n| *n <= crate::evidence::MAX_COUNT)
                .map(Some)
                .ok_or_else(|| {
                    ReportError::Validation(format!(
                        "operation observation.{key} must be a nonnegative exact JSON integer"
                    ))
                }),
            None if required => Err(ReportError::Validation(format!(
                "operation observation is missing '{key}'"
            ))),
            None => Ok(None),
        }
    };
    let group = |keys: &[&str], name: &str| -> Result<bool, ReportError> {
        let present = keys.iter().filter(|key| m.contains_key(**key)).count();
        if present != 0 && present != keys.len() {
            return Err(ReportError::Validation(format!(
                "operation observation has a partial {name} field group"
            )));
        }
        Ok(present != 0)
    };
    let test_id = text("test_id", require_test_id)?;
    let op = text("op", true)?;
    let calls_attempted = count("calls_attempted", true)?.unwrap();
    let calls_completed = count("calls_completed", true)?.unwrap();
    let host_unreachable = count("host_unreachable", true)?.unwrap();

    let has_heap = group(&["worker_entered", "heap_measurements", "max_peak"], "heap")?;
    let worker_entered = count("worker_entered", has_heap)?;
    let heap_measurements = count("heap_measurements", has_heap)?;
    let max_peak = if has_heap {
        Some(match m.get("max_peak") {
            Some(JsonValue::Null) => None,
            Some(v) => Some(
                v.as_i64()
                    .and_then(|n| u64::try_from(n).ok())
                    .filter(|n| *n <= crate::evidence::MAX_COUNT)
                    .ok_or_else(|| ReportError::Validation(
                        "operation observation.max_peak must be null or a nonnegative exact JSON integer".into(),
                    ))?,
            ),
            None => unreachable!("group checked"),
        })
    } else {
        None
    };
    let has_heap_bound = group(
        &["heap_bound_checks", "heap_bound_violations"],
        "heap-bound",
    )?;
    let heap_bound_checks = count("heap_bound_checks", has_heap_bound)?;
    let heap_bound_violations = count("heap_bound_violations", has_heap_bound)?;
    let has_post = group(
        &[
            "post_outside_refinement",
            "post_refinement_unavailable",
            "post_rows",
        ],
        "postcondition",
    )?;
    let post_outside_refinement = count("post_outside_refinement", has_post)?;
    let post_refinement_unavailable = count("post_refinement_unavailable", has_post)?;
    let post_rows = if has_post {
        let rows = m["post_rows"]
            .as_array()
            .filter(|rows| rows.len() <= 32)
            .ok_or_else(|| {
                ReportError::Validation(
                    "operation observation.post_rows must be an array of at most 32 rows".into(),
                )
            })?;
        Some(
            rows.iter()
                .map(|row| {
                    let row = row.as_object().ok_or_else(|| {
                        ReportError::Validation("post_rows entries must be objects".into())
                    })?;
                    exact_keys(
                        row,
                        &["row", "satisfied", "violated", "unevaluable", "not_reached"],
                        "post_rows entry",
                    )?;
                    let n = |key: &str| -> Result<u64, ReportError> {
                        row.get(key)
                            .and_then(JsonValue::as_i64)
                            .and_then(|n| u64::try_from(n).ok())
                            .filter(|n| *n <= crate::evidence::MAX_COUNT)
                            .ok_or_else(|| {
                                ReportError::Validation(format!(
                                    "post_rows.{key} must be a nonnegative exact JSON integer"
                                ))
                            })
                    };
                    Ok(PostRowObservation {
                        row: n("row")?,
                        satisfied: n("satisfied")?,
                        violated: n("violated")?,
                        unevaluable: n("unevaluable")?,
                        not_reached: n("not_reached")?,
                    })
                })
                .collect::<Result<Vec<_>, ReportError>>()?,
        )
    } else {
        None
    };
    let has_output = group(
        &[
            "output_checks",
            "output_passed",
            "output_violations",
            "output_unevaluable",
        ],
        "output-bound",
    )?;
    let output_checks = count("output_checks", has_output)?;
    let output_passed = count("output_passed", has_output)?;
    let output_violations = count("output_violations", has_output)?;
    let output_unevaluable = count("output_unevaluable", has_output)?;
    let failures = m
        .get("monitor_failures")
        .and_then(JsonValue::as_array)
        .filter(|items| items.len() <= 4096)
        .ok_or_else(|| {
            ReportError::Validation(
                "operation observation.monitor_failures must be an array of at most 4096 entries"
                    .into(),
            )
        })?;
    let monitor_failures = failures
        .iter()
        .map(|failure| {
            let f = failure.as_object().ok_or_else(|| {
                ReportError::Validation("monitor_failures entries must be objects".into())
            })?;
            exact_keys(f, &["call_index", "kind", "row", "note"], "monitor failure")?;
            let n = |key: &str| -> Result<u64, ReportError> {
                f.get(key)
                    .and_then(JsonValue::as_i64)
                    .and_then(|n| u64::try_from(n).ok())
                    .filter(|n| *n <= crate::evidence::MAX_COUNT)
                    .ok_or_else(|| {
                        ReportError::Validation(format!(
                            "monitor failure.{key} must be a nonnegative exact JSON integer"
                        ))
                    })
            };
            let kind = f.get("kind").and_then(JsonValue::as_str).ok_or_else(|| {
                ReportError::Validation("monitor failure.kind must be a string".into())
            })?;
            let note = f.get("note").and_then(JsonValue::as_str).ok_or_else(|| {
                ReportError::Validation("monitor failure.note must be a string".into())
            })?;
            let row = match f.get("row") {
                None => None,
                Some(v) => Some(
                    v.as_i64()
                        .and_then(|n| u64::try_from(n).ok())
                        .filter(|n| *n <= crate::evidence::MAX_COUNT)
                        .ok_or_else(|| {
                            ReportError::Validation(
                                "monitor failure.row must be a nonnegative exact JSON integer"
                                    .into(),
                            )
                        })?,
                ),
            };
            Ok(MonitorFailure {
                call_index: n("call_index")?,
                kind: kind.to_string(),
                row,
                note: note.to_string(),
            })
        })
        .collect::<Result<Vec<_>, ReportError>>()?;

    Ok(OperationObservation {
        test_id,
        op,
        calls_attempted,
        calls_completed,
        host_unreachable,
        worker_entered,
        heap_measurements,
        max_peak,
        heap_bound_checks,
        heap_bound_violations,
        post_outside_refinement,
        post_refinement_unavailable,
        post_rows,
        output_checks,
        output_passed,
        output_violations,
        output_unevaluable,
        monitor_failures,
    })
}

const MAX_STATE_ROLE_TEST_ID_BYTES: usize = crate::evidence::MAX_OBSERVATION_TEST_ID_BYTES;

fn role_count(
    value: Option<&JsonValue>,
    what: &str,
    required: bool,
) -> Result<Option<u64>, ReportError> {
    match value {
        Some(value) => value
            .as_i64()
            .and_then(|n| u64::try_from(n).ok())
            .filter(|n| *n <= crate::evidence::MAX_COUNT)
            .map(Some)
            .ok_or_else(|| {
                ReportError::Validation(format!(
                    "{what} must be a nonnegative exact JSON integer no greater than 2^53"
                ))
            }),
        None if required => Err(ReportError::Validation(format!("{what} is required"))),
        None => Ok(None),
    }
}

fn role_text(value: Option<&JsonValue>, what: &str) -> Result<String, ReportError> {
    value
        .and_then(JsonValue::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| ReportError::Validation(format!("{what} must be a non-empty string")))
}

fn role_digest(value: Option<&JsonValue>, what: &str) -> Result<String, ReportError> {
    let digest = role_text(value, what)?;
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(ReportError::Validation(format!(
            "{what} must be 64 lowercase hexadecimal digits"
        )));
    }
    Ok(digest)
}

pub(crate) fn state_role_observation_to_json(
    value: &StateRoleObservation,
    include_test_id: bool,
) -> JsonValue {
    let mut map = BTreeMap::new();
    if include_test_id {
        map.insert("test_id".into(), JsonValue::String(value.test_id.clone()));
    }
    map.insert("op".into(), JsonValue::String(value.op.clone()));
    map.insert("role".into(), JsonValue::String(value.role.clone()));
    map.insert("role_inv".into(), JsonValue::String(value.role_inv.clone()));
    map.insert(
        "state_type".into(),
        JsonValue::String(value.state_type.clone()),
    );
    let count = JsonValue::from_u64;
    map.insert("calls_attempted".into(), count(value.calls_attempted));
    map.insert("calls_completed".into(), count(value.calls_completed));
    if let Some(row) = value.closure_row {
        map.insert(
            "closure_row".into(),
            row.map(count).unwrap_or(JsonValue::Null),
        );
    }
    for (key, field) in [
        ("closure_row_sha256", value.closure_row_sha256.as_ref()),
        ("init_example", value.init_example.as_ref()),
        ("init_example_sha256", value.init_example_sha256.as_ref()),
        ("init_config_sha256", value.init_config_sha256.as_ref()),
        ("init_config_type", value.init_config_type.as_ref()),
    ] {
        if let Some(field) = field {
            map.insert(key.into(), JsonValue::String(field.clone()));
        }
    }
    if let Some(marker) = value.init_no_argument {
        map.insert("init_no_argument".into(), JsonValue::Bool(marker));
    }
    for (key, field) in [
        ("post_outside_refinement", value.post_outside_refinement),
        (
            "post_refinement_unavailable",
            value.post_refinement_unavailable,
        ),
        ("closure_reached", value.closure_reached),
        ("closure_satisfied", value.closure_satisfied),
        ("closure_violated", value.closure_violated),
        ("closure_unevaluable", value.closure_unevaluable),
        ("closure_not_reached", value.closure_not_reached),
        ("true_antecedent_satisfied", value.true_antecedent_satisfied),
        ("init_admitted_completed", value.init_admitted_completed),
    ] {
        if let Some(field) = field {
            map.insert(key.into(), count(field));
        }
    }
    JsonValue::Object(map)
}

pub(crate) fn state_role_observation_from_json(
    value: &JsonValue,
    require_test_id: bool,
) -> Result<StateRoleObservation, ReportError> {
    let map = value.as_object().ok_or_else(|| {
        ReportError::Validation("state role observation must be an object".into())
    })?;
    const KEYS: &[&str] = &[
        "test_id",
        "op",
        "role",
        "role_inv",
        "state_type",
        "calls_attempted",
        "calls_completed",
        "closure_row",
        "closure_row_sha256",
        "post_outside_refinement",
        "post_refinement_unavailable",
        "closure_reached",
        "closure_satisfied",
        "closure_violated",
        "closure_unevaluable",
        "closure_not_reached",
        "true_antecedent_satisfied",
        "init_example",
        "init_example_sha256",
        "init_config_sha256",
        "init_config_type",
        "init_no_argument",
        "init_admitted_completed",
    ];
    exact_keys(map, KEYS, "state role observation")?;

    let test_id = match map.get("test_id") {
        Some(JsonValue::String(id))
            if require_test_id && id.len() <= MAX_STATE_ROLE_TEST_ID_BYTES =>
        {
            id.clone()
        }
        Some(JsonValue::String(id)) if require_test_id => {
            return Err(ReportError::Validation(format!(
                "state role observation test_id exceeds {MAX_STATE_ROLE_TEST_ID_BYTES} bytes"
            )))
        }
        Some(_) if require_test_id => {
            return Err(ReportError::Validation(
                "state role observation.test_id must be a string".into(),
            ))
        }
        Some(_) => {
            return Err(ReportError::Validation(
                "manifest state role observation must not contain test_id".into(),
            ))
        }
        None if require_test_id => {
            return Err(ReportError::Validation(
                "state role observation is missing test_id".into(),
            ))
        }
        None => String::new(),
    };
    let op = role_text(map.get("op"), "state role observation.op")?;
    let role = role_text(map.get("role"), "state role observation.role")?;
    if role != "step" && role != "init" {
        return Err(ReportError::Validation(
            "state role observation.role must be `step` or `init`".into(),
        ));
    }
    let role_inv = role_text(map.get("role_inv"), "state role observation.role_inv")?;
    let state_type = role_text(map.get("state_type"), "state role observation.state_type")?;
    let calls_attempted = role_count(map.get("calls_attempted"), "calls_attempted", true)?.unwrap();
    let calls_completed = role_count(map.get("calls_completed"), "calls_completed", true)?.unwrap();
    if calls_completed > calls_attempted {
        return Err(ReportError::Validation(
            "state role observation requires calls_completed <= calls_attempted".into(),
        ));
    }

    let closure_row = if role == "step" {
        let row = match map.get("closure_row") {
            Some(JsonValue::Null) => None,
            Some(value) => role_count(Some(value), "closure_row", true)?,
            None => {
                return Err(ReportError::Validation(
                    "step state role observation is missing closure_row".into(),
                ))
            }
        };
        if row == Some(0) {
            return Err(ReportError::Validation(
                "closure_row must be one-based".into(),
            ));
        }
        Some(row)
    } else {
        if map.keys().any(|key| key.starts_with("closure_"))
            || map.contains_key("closure_row")
            || map.contains_key("post_outside_refinement")
            || map.contains_key("post_refinement_unavailable")
            || map.contains_key("true_antecedent_satisfied")
        {
            return Err(ReportError::Validation(
                "init state role observation cannot contain closure fields".into(),
            ));
        }
        None
    };

    let row_fields = [
        "closure_row_sha256",
        "post_outside_refinement",
        "post_refinement_unavailable",
        "closure_reached",
        "closure_satisfied",
        "closure_violated",
        "closure_unevaluable",
        "closure_not_reached",
        "true_antecedent_satisfied",
    ];
    let row_group_present = row_fields
        .iter()
        .filter(|key| map.contains_key(**key))
        .count();
    if role == "step" {
        if closure_row == Some(None) && row_group_present != 0 {
            return Err(ReportError::Validation(
                "a step role without a recognized closure row must omit row-only fields".into(),
            ));
        }
        if closure_row.is_some_and(|row| row.is_some()) && row_group_present != row_fields.len() {
            return Err(ReportError::Validation(
                "a recognized closure row requires its complete counter group".into(),
            ));
        }
    }
    let closure_row_sha256 = match map.get("closure_row_sha256") {
        Some(value) => Some(role_digest(Some(value), "closure_row_sha256")?),
        None => None,
    };
    if closure_row_sha256.is_some() != closure_row.is_some_and(|row| row.is_some()) {
        return Err(ReportError::Validation(
            "closure row digest presence must match a recognized closure row".into(),
        ));
    }
    let counter = |key: &str| role_count(map.get(key), key, false);
    let post_outside_refinement = counter("post_outside_refinement")?;
    let post_refinement_unavailable = counter("post_refinement_unavailable")?;
    let closure_reached = counter("closure_reached")?;
    let closure_satisfied = counter("closure_satisfied")?;
    let closure_violated = counter("closure_violated")?;
    let closure_unevaluable = counter("closure_unevaluable")?;
    let closure_not_reached = counter("closure_not_reached")?;
    let true_antecedent_satisfied = counter("true_antecedent_satisfied")?;
    let row_counts = [
        post_outside_refinement,
        post_refinement_unavailable,
        closure_reached,
        closure_satisfied,
        closure_violated,
        closure_unevaluable,
        closure_not_reached,
        true_antecedent_satisfied,
    ];
    if role == "step" && closure_row.is_some_and(|row| row.is_some()) {
        if row_counts.iter().any(Option::is_none) {
            return Err(ReportError::Validation(
                "recognized closure row has missing counters".into(),
            ));
        }
        let f = post_outside_refinement.unwrap();
        let u = post_refinement_unavailable.unwrap();
        let k = calls_completed
            .checked_sub(f)
            .and_then(|x| x.checked_sub(u))
            .ok_or_else(|| {
                ReportError::Validation("closure refinement counters exceed calls_completed".into())
            })?;
        let reached = closure_reached.unwrap();
        let row_sum = closure_satisfied
            .unwrap()
            .checked_add(closure_violated.unwrap())
            .and_then(|x| x.checked_add(closure_unevaluable.unwrap()))
            .ok_or_else(|| ReportError::Validation("closure row counter overflow".into()))?;
        if row_sum != reached
            || reached > k
            || closure_not_reached.unwrap() != k - reached
            || true_antecedent_satisfied.unwrap() > closure_satisfied.unwrap()
        {
            return Err(ReportError::Validation(
                "closure row counters violate the E8a reach/short-circuit equations".into(),
            ));
        }
    }

    let init_keys = [
        "init_example",
        "init_example_sha256",
        "init_config_sha256",
        "init_config_type",
    ];
    let init_group_present = init_keys
        .iter()
        .filter(|key| map.contains_key(**key))
        .count();
    let init_no_argument = match map.get("init_no_argument") {
        Some(JsonValue::Bool(true)) => Some(true),
        Some(_) => {
            return Err(ReportError::Validation(
                "init_no_argument must be the literal true when present".into(),
            ));
        }
        None => None,
    };
    if role == "step"
        && (init_group_present != 0
            || init_no_argument.is_some()
            || map.contains_key("init_admitted_completed"))
    {
        return Err(ReportError::Validation(
            "step state role observation cannot contain init fields".into(),
        ));
    }
    let init_example = match map.get("init_example") {
        Some(value) => Some(role_text(Some(value), "init_example")?),
        None => None,
    };
    let init_example_sha256 = match map.get("init_example_sha256") {
        Some(value) => Some(role_digest(Some(value), "init_example_sha256")?),
        None => None,
    };
    let init_config_sha256 = match map.get("init_config_sha256") {
        Some(value) => Some(role_digest(Some(value), "init_config_sha256")?),
        None => None,
    };
    let init_config_type = match map.get("init_config_type") {
        Some(value) => Some(role_text(Some(value), "init_config_type")?),
        None => None,
    };
    let init_admitted_completed = role_count(
        map.get("init_admitted_completed"),
        "init_admitted_completed",
        false,
    )?;
    if role == "init" {
        let base_identity_present = init_example.is_some() && init_example_sha256.is_some();
        let unary_config_present = init_config_sha256.is_some() && init_config_type.is_some();
        let identity_valid = if !base_identity_present {
            init_example.is_none()
                && init_example_sha256.is_none()
                && init_config_sha256.is_none()
                && init_config_type.is_none()
                && init_no_argument.is_none()
        } else if init_no_argument == Some(true) {
            !init_config_sha256.is_some() && !init_config_type.is_some()
        } else {
            unary_config_present
        };
        if !identity_valid {
            return Err(ReportError::Validation(
                "selected init identity must be complete and match exactly one argument form"
                    .into(),
            ));
        }
        if init_example.is_some() != init_admitted_completed.is_some() {
            return Err(ReportError::Validation(
                "init_admitted_completed is present exactly on the selected init example".into(),
            ));
        }
        if let Some(admitted) = init_admitted_completed {
            if calls_attempted > 1
                || calls_completed > 1
                || admitted > 1
                || admitted > calls_completed
                || (init_no_argument == Some(true) && admitted != calls_completed)
            {
                return Err(ReportError::Validation(
                    "selected initializer observation exceeds its single-call limit".into(),
                ));
            }
        }
    }

    Ok(StateRoleObservation {
        test_id,
        op,
        role,
        role_inv,
        state_type,
        calls_attempted,
        calls_completed,
        closure_row,
        closure_row_sha256,
        post_outside_refinement,
        post_refinement_unavailable,
        closure_reached,
        closure_satisfied,
        closure_violated,
        closure_unevaluable,
        closure_not_reached,
        true_antecedent_satisfied,
        init_example,
        init_example_sha256,
        init_config_sha256,
        init_config_type,
        init_no_argument,
        init_admitted_completed,
    })
}

fn state_role_summary_to_json(value: &StateRoleSummary) -> JsonValue {
    let mut map = BTreeMap::from([
        ("op".into(), JsonValue::String(value.op.clone())),
        ("role".into(), JsonValue::String(value.role.clone())),
        ("role_inv".into(), JsonValue::String(value.role_inv.clone())),
        (
            "state_type".into(),
            JsonValue::String(value.state_type.clone()),
        ),
    ]);
    if let Some(row) = value.closure_row {
        map.insert(
            "closure_row".into(),
            row.map(JsonValue::from_u64).unwrap_or(JsonValue::Null),
        );
    }
    for (key, field) in [
        ("closure_row_sha256", value.closure_row_sha256.as_ref()),
        ("init_example", value.init_example.as_ref()),
        ("init_example_sha256", value.init_example_sha256.as_ref()),
        ("init_config_sha256", value.init_config_sha256.as_ref()),
        ("init_config_type", value.init_config_type.as_ref()),
        ("closure", value.closure.as_ref()),
        ("init", value.init.as_ref()),
    ] {
        if let Some(field) = field {
            map.insert(key.into(), JsonValue::String(field.clone()));
        }
    }
    if let Some(marker) = value.init_no_argument {
        map.insert("init_no_argument".into(), JsonValue::Bool(marker));
    }
    JsonValue::Object(map)
}

fn state_role_summary_from_json(value: &JsonValue) -> Result<StateRoleSummary, ReportError> {
    let map = value
        .as_object()
        .ok_or_else(|| ReportError::Validation("state role summary must be an object".into()))?;
    const KEYS: &[&str] = &[
        "op",
        "role",
        "role_inv",
        "state_type",
        "closure_row",
        "closure_row_sha256",
        "init_example",
        "init_example_sha256",
        "init_config_sha256",
        "init_config_type",
        "init_no_argument",
        "closure",
        "init",
    ];
    exact_keys(map, KEYS, "state role summary")?;
    let op = role_text(map.get("op"), "state role summary.op")?;
    let role = role_text(map.get("role"), "state role summary.role")?;
    let role_inv = role_text(map.get("role_inv"), "state role summary.role_inv")?;
    let state_type = role_text(map.get("state_type"), "state role summary.state_type")?;
    let closure_row = match map.get("closure_row") {
        Some(JsonValue::Null) => Some(None),
        Some(value) => {
            let row = role_count(Some(value), "state role summary.closure_row", true)?.unwrap();
            if row == 0 {
                return Err(ReportError::Validation(
                    "summary closure_row must be one-based".into(),
                ));
            }
            Some(Some(row))
        }
        None => None,
    };
    let closure_row_sha256 = match map.get("closure_row_sha256") {
        Some(value) => Some(role_digest(
            Some(value),
            "state role summary.closure_row_sha256",
        )?),
        None => None,
    };
    let init_example = map
        .get("init_example")
        .map(|value| role_text(Some(value), "state role summary.init_example"))
        .transpose()?;
    let init_example_sha256 = map
        .get("init_example_sha256")
        .map(|value| role_digest(Some(value), "state role summary.init_example_sha256"))
        .transpose()?;
    let init_config_sha256 = map
        .get("init_config_sha256")
        .map(|value| role_digest(Some(value), "state role summary.init_config_sha256"))
        .transpose()?;
    let init_config_type = map
        .get("init_config_type")
        .map(|value| role_text(Some(value), "state role summary.init_config_type"))
        .transpose()?;
    let init_no_argument = match map.get("init_no_argument") {
        Some(JsonValue::Bool(true)) => Some(true),
        Some(_) => {
            return Err(ReportError::Validation(
                "state role summary.init_no_argument must be the literal true".into(),
            ));
        }
        None => None,
    };
    let closure = map
        .get("closure")
        .map(|value| role_text(Some(value), "state role summary.closure"))
        .transpose()?;
    let init = map
        .get("init")
        .map(|value| role_text(Some(value), "state role summary.init"))
        .transpose()?;
    match role.as_str() {
        "step"
            if closure.is_some()
                && init.is_none()
                && matches!(closure.as_deref(), Some("evidenced" | "open")) =>
        {
            if closure_row.is_none() {
                return Err(ReportError::Validation(
                    "step summary requires closure_row as a number or null".into(),
                ));
            }
            if closure_row_sha256.is_some() != closure_row.is_some_and(|row| row.is_some()) {
                return Err(ReportError::Validation(
                    "summary closure digest presence must match a selected row".into(),
                ));
            }
            if closure.as_deref() == Some("evidenced")
                && !closure_row.is_some_and(|row| row.is_some())
            {
                return Err(ReportError::Validation(
                    "closure cannot be evidenced without a recognized source row".into(),
                ));
            }
            if init_example.is_some()
                || init_example_sha256.is_some()
                || init_config_sha256.is_some()
                || init_config_type.is_some()
                || init_no_argument.is_some()
            {
                return Err(ReportError::Validation(
                    "step summary cannot contain init identity".into(),
                ));
            }
        }
        "init"
            if init.is_some()
                && closure.is_none()
                && matches!(init.as_deref(), Some("evidenced" | "not-stated")) =>
        {
            let base_present = init_example.is_some() && init_example_sha256.is_some();
            let config_present = init_config_sha256.is_some() && init_config_type.is_some();
            let selected_identity_valid = if !base_present {
                init_example.is_none()
                    && init_example_sha256.is_none()
                    && init_config_sha256.is_none()
                    && init_config_type.is_none()
                    && init_no_argument.is_none()
            } else if init_no_argument == Some(true) {
                init_config_sha256.is_none() && init_config_type.is_none()
            } else {
                config_present
            };
            if !selected_identity_valid {
                return Err(ReportError::Validation(
                    "summary selected init identity is incomplete or mixes argument forms".into(),
                ));
            }
            if init.as_deref() == Some("evidenced") && !base_present {
                return Err(ReportError::Validation(
                    "init cannot be evidenced without its selected example identity".into(),
                ));
            }
            if closure_row.is_some() || closure_row_sha256.is_some() {
                return Err(ReportError::Validation(
                    "init summary cannot contain closure identity".into(),
                ));
            }
        }
        _ => {
            return Err(ReportError::Validation(
                "state role summary has inconsistent role/status fields".into(),
            ))
        }
    }
    Ok(StateRoleSummary {
        op,
        role,
        role_inv,
        state_type,
        closure_row,
        closure_row_sha256,
        init_example,
        init_example_sha256,
        init_config_sha256,
        init_config_type,
        init_no_argument,
        closure,
        init,
    })
}

fn state_role_context_from_json(value: &JsonValue) -> Result<StateRoleContext, ReportError> {
    let context = value
        .as_object()
        .ok_or_else(|| ReportError::Validation("state_role_context must be an object".into()))?;
    exact_keys(
        context,
        &["spec_sha256", "source_sha256", "bindings_sha256"],
        "state_role_context",
    )?;
    Ok(StateRoleContext {
        spec_sha256: role_digest(context.get("spec_sha256"), "state_role_context.spec_sha256")?,
        source_sha256: role_digest(
            context.get("source_sha256"),
            "state_role_context.source_sha256",
        )?,
        bindings_sha256: role_digest(
            context.get("bindings_sha256"),
            "state_role_context.bindings_sha256",
        )?,
    })
}

fn discharged_to_json(d: &DischargedAssumption) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert("id".into(), JsonValue::String(d.id.clone()));
    m.insert("rung".into(), JsonValue::String(d.rung.clone()));
    m.insert("stack".into(), JsonValue::String(d.stack.clone()));
    m.insert("evidence".into(), strings(&d.evidence));
    if !d.pinned.is_empty() {
        m.insert(
            "pinned".into(),
            JsonValue::Object(
                d.pinned
                    .iter()
                    .map(|(k, v)| (k.clone(), JsonValue::String(v.clone())))
                    .collect(),
            ),
        );
    }
    if !d.scope.is_empty() {
        m.insert("scope".into(), JsonValue::String(d.scope.clone()));
    }
    JsonValue::Object(m)
}

fn discharged_from_json(v: &JsonValue) -> Result<DischargedAssumption, ReportError> {
    let o = v
        .as_object()
        .ok_or_else(|| ReportError::Validation("proof.discharged items must be objects".into()))?;
    exact_keys(
        o,
        &["id", "rung", "stack", "evidence", "pinned", "scope"],
        "proof.discharged item",
    )?;
    let pinned = match o.get("pinned") {
        None => BTreeMap::new(),
        Some(p) => crate::catalogue::parse_pinned_object(p, "proof.discharged", false)
            .map_err(|e| ReportError::Validation(e.0))?,
    };
    Ok(DischargedAssumption {
        id: strict_text(o.get("id"), "proof.discharged.id")?,
        rung: strict_text(o.get("rung"), "proof.discharged.rung")?,
        stack: strict_text(o.get("stack"), "proof.discharged.stack")?,
        evidence: strict_strings(o.get("evidence"), "proof.discharged.evidence")?,
        pinned,
        scope: match o.get("scope") {
            None => String::new(),
            Some(s) => strict_text(Some(s), "proof.discharged.scope")?,
        },
    })
}

#[cfg(test)]
mod operation_observation_tests {
    use super::*;

    fn valid() -> OperationObservation {
        OperationObservation {
            test_id: "warrant/b1/exhaustive/step/output-bound".into(),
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
            post_rows: Some(vec![PostRowObservation {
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

    #[test]
    fn flat_combined_observation_roundtrips_zero_peak_and_explicit_zeroes() {
        let original = valid();
        let json = observation_to_json(&original, true).to_pretty_string(2);
        let decoded = JsonValue::parse(&json).unwrap();
        assert_eq!(observation_from_json(&decoded, true).unwrap(), original);
        assert!(json.contains("\"max_peak\": 0"));
        assert!(json.contains("\"heap_bound_violations\": 0"));
        assert!(json.contains("\"monitor_failures\": []"));
    }

    #[test]
    fn typed_b1_counts_keep_exact_max_and_oversized_json_tokens() {
        let mut at_limit = valid();
        at_limit.calls_attempted = crate::evidence::MAX_COUNT;
        let rendered = observation_to_json(&at_limit, true).to_pretty_string(2);
        assert!(rendered.contains("\"calls_attempted\": 9007199254740992"));

        let mut over_limit = valid();
        over_limit.calls_attempted = crate::evidence::MAX_COUNT + 1;
        let rendered = observation_to_json(&over_limit, true).to_pretty_string(2);
        assert!(rendered.contains("\"calls_attempted\": 9007199254740993"));
        let decoded = JsonValue::parse(&rendered).unwrap();
        let error = observation_from_json(&decoded, true).unwrap_err();
        assert!(error.to_string().contains("calls_attempted"), "{error}");
    }

    #[test]
    fn zero_peak_null_and_absent_heap_feature_are_distinct() {
        let mut unobserved = valid();
        unobserved.worker_entered = None;
        unobserved.heap_measurements = None;
        unobserved.max_peak = None;
        unobserved.heap_bound_checks = None;
        unobserved.heap_bound_violations = None;
        unobserved.test_id.clear();
        let json = observation_to_json(&unobserved, false).to_pretty_string(2);
        let decoded = JsonValue::parse(&json).unwrap();
        assert_eq!(observation_from_json(&decoded, false).unwrap(), unobserved);

        let mut no_peak = valid();
        no_peak.heap_measurements = Some(0);
        no_peak.max_peak = Some(None);
        no_peak.heap_bound_checks = Some(0);
        no_peak.test_id.clear();
        let json = observation_to_json(&no_peak, false).to_pretty_string(2);
        let decoded = JsonValue::parse(&json).unwrap();
        assert_eq!(observation_from_json(&decoded, false).unwrap(), no_peak);
    }

    #[test]
    fn incomplete_groups_unknown_fields_and_missing_required_counters_refuse() {
        let base = observation_to_json(&valid(), false);
        let mut missing = base.clone();
        let JsonValue::Object(ref mut row) = missing else {
            panic!("object")
        };
        row.remove("calls_attempted");
        assert!(observation_from_json(&missing, false)
            .unwrap_err()
            .to_string()
            .contains("calls_attempted"));

        let mut partial = base.clone();
        let JsonValue::Object(ref mut row) = partial else {
            panic!("object")
        };
        row.remove("heap_measurements");
        assert!(observation_from_json(&partial, false)
            .unwrap_err()
            .to_string()
            .contains("partial heap"));

        let mut unknown = base;
        let JsonValue::Object(ref mut row) = unknown else {
            panic!("object")
        };
        row.insert("heap_observed_calls".into(), JsonValue::Number(1.0));
        assert!(observation_from_json(&unknown, false)
            .unwrap_err()
            .to_string()
            .contains("unknown field"));
    }
}

#[cfg(test)]
mod state_role_report_tests {
    use super::*;

    fn object_mut(value: &mut JsonValue) -> &mut BTreeMap<String, JsonValue> {
        match value {
            JsonValue::Object(map) => map,
            _ => panic!("test fixture must be an object"),
        }
    }

    fn step(row: Option<u64>) -> StateRoleObservation {
        let recognized = row.is_some();
        StateRoleObservation {
            test_id: "warrant/thread/example/step_honest".into(),
            op: "advance".into(),
            role: "step".into(),
            role_inv: "thread_inv".into(),
            state_type: "Thread".into(),
            calls_attempted: 1,
            calls_completed: 1,
            closure_row: Some(row),
            closure_row_sha256: recognized.then(|| "a".repeat(64)),
            post_outside_refinement: recognized.then_some(0),
            post_refinement_unavailable: recognized.then_some(0),
            closure_reached: recognized.then_some(1),
            closure_satisfied: recognized.then_some(1),
            closure_violated: recognized.then_some(0),
            closure_unevaluable: recognized.then_some(0),
            closure_not_reached: recognized.then_some(0),
            true_antecedent_satisfied: recognized.then_some(1),
            init_example: None,
            init_example_sha256: None,
            init_config_sha256: None,
            init_config_type: None,
            init_no_argument: None,
            init_admitted_completed: None,
        }
    }

    fn init(selected: bool) -> StateRoleObservation {
        StateRoleObservation {
            test_id: if selected {
                "warrant/thread/example/start_honest"
            } else {
                "warrant/thread/example/other"
            }
            .into(),
            op: "start".into(),
            role: "init".into(),
            role_inv: "thread_inv".into(),
            state_type: "Thread".into(),
            calls_attempted: u64::from(selected),
            calls_completed: u64::from(selected),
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
            init_example: selected.then(|| "start_honest".into()),
            init_example_sha256: selected.then(|| "b".repeat(64)),
            init_config_sha256: selected.then(|| "c".repeat(64)),
            init_config_type: selected.then(|| "Config".into()),
            init_no_argument: None,
            init_admitted_completed: selected.then_some(1),
        }
    }

    #[test]
    fn step_rows_round_trip_null_and_complete_forms() {
        for value in [step(Some(1)), step(None)] {
            let json = state_role_observation_to_json(&value, true);
            let parsed = state_role_observation_from_json(&json, true).unwrap();
            assert_eq!(parsed, value);
        }
    }

    #[test]
    fn typed_b2_counts_keep_exact_max_and_oversized_json_tokens() {
        let mut at_limit = step(Some(1));
        at_limit.calls_attempted = crate::evidence::MAX_COUNT;
        let rendered = state_role_observation_to_json(&at_limit, true).to_pretty_string(2);
        assert!(rendered.contains("\"calls_attempted\": 9007199254740992"));

        let mut over_limit = step(Some(1));
        over_limit.calls_attempted = crate::evidence::MAX_COUNT + 1;
        let rendered = state_role_observation_to_json(&over_limit, true).to_pretty_string(2);
        assert!(rendered.contains("\"calls_attempted\": 9007199254740993"));
        let decoded = JsonValue::parse(&rendered).unwrap();
        let error = state_role_observation_from_json(&decoded, true).unwrap_err();
        assert!(error.to_string().contains("calls_attempted"), "{error}");
    }

    #[test]
    fn init_identity_is_present_only_for_the_selected_example() {
        for value in [init(true), init(false)] {
            let json = state_role_observation_to_json(&value, true);
            let parsed = state_role_observation_from_json(&json, true).unwrap();
            assert_eq!(parsed, value);
            if value.init_example.is_none() {
                assert!(!json
                    .as_object()
                    .unwrap()
                    .contains_key("init_admitted_completed"));
            }
        }
    }

    #[test]
    fn nullary_initializer_wire_is_strict_and_preserves_typed_false() {
        let mut value = init(true);
        value.init_config_sha256 = None;
        value.init_config_type = None;
        value.init_no_argument = Some(true);
        let json = state_role_observation_to_json(&value, true);
        assert_eq!(
            state_role_observation_from_json(&json, true).unwrap(),
            value
        );

        let mut false_json = json.clone();
        object_mut(&mut false_json).insert("init_no_argument".into(), JsonValue::Bool(false));
        assert!(state_role_observation_from_json(&false_json, true).is_err());
        assert!(state_role_observation_from_json(
            &JsonValue::parse(
                &state_role_observation_to_json(
                    &StateRoleObservation {
                        init_no_argument: Some(false),
                        ..value.clone()
                    },
                    true
                )
                .to_pretty_string(2)
            )
            .unwrap(),
            true,
        )
        .is_err());

        let mut null_json = json.clone();
        object_mut(&mut null_json).insert("init_no_argument".into(), JsonValue::Null);
        assert!(state_role_observation_from_json(&null_json, true).is_err());
        let mut mixed_json = json.clone();
        object_mut(&mut mixed_json).insert(
            "init_config_type".into(),
            JsonValue::String("Config".into()),
        );
        assert!(state_role_observation_from_json(&mixed_json, true).is_err());
        let mut partial_json = json;
        object_mut(&mut partial_json).remove("init_example_sha256");
        assert!(state_role_observation_from_json(&partial_json, true).is_err());
    }

    #[test]
    fn role_observations_reject_partial_or_inconsistent_groups() {
        let mut json = state_role_observation_to_json(&step(Some(1)), true);
        object_mut(&mut json).remove("true_antecedent_satisfied");
        assert!(state_role_observation_from_json(&json, true).is_err());

        let mut json = state_role_observation_to_json(&step(Some(1)), true);
        object_mut(&mut json).insert("closure_not_reached".into(), JsonValue::Number(1.0));
        assert!(state_role_observation_from_json(&json, true)
            .unwrap_err()
            .to_string()
            .contains("equations"));

        let mut json = state_role_observation_to_json(&step(None), true);
        object_mut(&mut json).insert("closure_satisfied".into(), JsonValue::Number(0.0));
        assert!(state_role_observation_from_json(&json, true).is_err());
    }

    #[test]
    fn role_observation_rejects_unknown_roles_and_long_ids_before_copying() {
        let mut json = state_role_observation_to_json(&step(None), true);
        object_mut(&mut json).insert("role".into(), JsonValue::String("driver".into()));
        assert!(state_role_observation_from_json(&json, true).is_err());

        let mut json = state_role_observation_to_json(&step(None), true);
        object_mut(&mut json).insert(
            "test_id".into(),
            JsonValue::String("x".repeat(MAX_STATE_ROLE_TEST_ID_BYTES + 1)),
        );
        assert!(state_role_observation_from_json(&json, true)
            .unwrap_err()
            .to_string()
            .contains("test_id exceeds"));
    }

    #[test]
    fn summaries_use_only_role_specific_status_and_identity() {
        let step_summary = StateRoleSummary {
            op: "advance".into(),
            role: "step".into(),
            role_inv: "thread_inv".into(),
            state_type: "Thread".into(),
            closure_row: Some(Some(1)),
            closure_row_sha256: Some("a".repeat(64)),
            init_example: None,
            init_example_sha256: None,
            init_config_sha256: None,
            init_config_type: None,
            init_no_argument: None,
            closure: Some("evidenced".into()),
            init: None,
        };
        let json = state_role_summary_to_json(&step_summary);
        assert_eq!(state_role_summary_from_json(&json).unwrap(), step_summary);

        let map = json.as_object().unwrap();
        let mut invalid = map.clone();
        invalid.insert("init".into(), JsonValue::String("evidenced".into()));
        assert!(state_role_summary_from_json(&JsonValue::Object(invalid)).is_err());

        let mut no_row = step_summary.clone();
        no_row.closure_row = Some(None);
        no_row.closure_row_sha256 = None;
        let no_row_json = state_role_summary_to_json(&no_row);
        assert!(state_role_summary_from_json(&no_row_json)
            .unwrap_err()
            .to_string()
            .contains("without a recognized source row"));

        let init_without_witness = StateRoleSummary {
            op: "start".into(),
            role: "init".into(),
            role_inv: "thread_inv".into(),
            state_type: "Thread".into(),
            closure_row: None,
            closure_row_sha256: None,
            init_example: None,
            init_example_sha256: None,
            init_config_sha256: None,
            init_config_type: None,
            init_no_argument: None,
            closure: None,
            init: Some("evidenced".into()),
        };
        let init_json = state_role_summary_to_json(&init_without_witness);
        assert!(state_role_summary_from_json(&init_json)
            .unwrap_err()
            .to_string()
            .contains("without its selected example"));

        let nullary = StateRoleSummary {
            op: "start".into(),
            role: "init".into(),
            role_inv: "thread_inv".into(),
            state_type: "Thread".into(),
            closure_row: None,
            closure_row_sha256: None,
            init_example: Some("start_honest".into()),
            init_example_sha256: Some("a".repeat(64)),
            init_config_sha256: None,
            init_config_type: None,
            init_no_argument: Some(true),
            closure: None,
            init: Some("not-stated".into()),
        };
        let nullary_json = state_role_summary_to_json(&nullary);
        assert_eq!(
            state_role_summary_from_json(&nullary_json).unwrap(),
            nullary
        );
        let mut false_marker = nullary_json.clone();
        object_mut(&mut false_marker).insert("init_no_argument".into(), JsonValue::Bool(false));
        assert!(state_role_summary_from_json(&false_marker).is_err());
        let mut mixed_marker = nullary_json;
        object_mut(&mut mixed_marker).insert(
            "init_config_sha256".into(),
            JsonValue::String("c".repeat(64)),
        );
        assert!(state_role_summary_from_json(&mixed_marker).is_err());
    }

    #[test]
    fn state_role_context_requires_all_three_exact_digests() {
        let expected = StateRoleContext {
            spec_sha256: "a".repeat(64),
            source_sha256: "b".repeat(64),
            bindings_sha256: "c".repeat(64),
        };
        let value = JsonValue::Object(BTreeMap::from([
            (
                "spec_sha256".into(),
                JsonValue::String(expected.spec_sha256.clone()),
            ),
            (
                "source_sha256".into(),
                JsonValue::String(expected.source_sha256.clone()),
            ),
            (
                "bindings_sha256".into(),
                JsonValue::String(expected.bindings_sha256.clone()),
            ),
        ]));
        assert_eq!(state_role_context_from_json(&value).unwrap(), expected);

        let mut missing = value.as_object().unwrap().clone();
        missing.remove("bindings_sha256");
        assert!(state_role_context_from_json(&JsonValue::Object(missing)).is_err());
        let mut extra = value.as_object().unwrap().clone();
        extra.insert(
            "host_mapping_sha256".into(),
            JsonValue::String("d".repeat(64)),
        );
        assert!(state_role_context_from_json(&JsonValue::Object(extra)).is_err());
    }
}
