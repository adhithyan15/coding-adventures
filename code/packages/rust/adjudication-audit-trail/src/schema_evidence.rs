//! # Warrant-evidence projections for the ADJ07 schema (audit-trail slice 1)
//!
//! Small public shims over the [`AuditTrail`](crate::AuditTrail) schema
//! types that exist so the audit-trail warrant can pin the wire format
//! through the evidence harness. A Warrant operation cannot take a
//! schema value (bindings map Warrant parameters to Rust parameters
//! 1:1, and only scalars/bytes cross), so each shim below selects one
//! scripted value from a `u64` code, runs it through the real
//! `serde_json` serialization (and, for trails, a deserialize +
//! re-serialize round-trip), and projects the outcome to bytes.
//!
//! The families have closed-form oracles (serde's documented
//! `rename_all` rules, struct field order, `BTreeMap` key order),
//! which is what makes them warrantable: models pin literal JSON
//! bytes. Stated gaps (see the warrant document): the v0.2 typed
//! `IRNode` payload upgrade, producers' trail-building logic,
//! persistence-layer behavior, and dialogue source semantics.
//!
//! Construction is always bounded: every case builds a fixed small
//! value (no loops over the code, no `fresh()`-style global state),
//! and the `u64` code selects by remainder, so every input maps to a
//! defined case. Serialization of these schema types never fails
//! (strings, numbers, bools, maps, and `serde_json::Value` only — no
//! maps with non-string keys, no untagged ambiguity), so the shims
//! return bare bytes with no `Result` twin and no panic path.
//! Fixture rule (sec review): floats must be finite — a NaN/inf
//! fixture literal would panic the infallible-serialization `unwrap`s.

use crate::{
    AdjudicationId, AdjudicationOutcome, AppendInfo, AuditTrail, BooleanFormula, CheckerResult,
    ClarificationKind, Configuration, DialogueOutcome, DialogueResponse, DialogueResponseSource,
    DialogueRung, DialogueTurn, Document, DocumentId, EngineArtifacts, IrNode, KbSummary, NodeId,
    NormalizationRecord, PassName, PassOutcome, SearchMode, TurnId, VersionedComponent, Violation,
    WmcResult,
};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// Family 1: schema version stamping (3 cases)
// ---------------------------------------------------------------------------

/// Number of [`schema_version_bytes`] cases.
pub const SCHEMA_VERSION_CASES: u64 = 3;

/// Pin schema-version stamping. Case 0 serializes the version stamped
/// by [`AuditTrail::new`]; case 1 the `CURRENT_SCHEMA_VERSION`
/// constant; case 2 the (empty) default `Configuration` version — a
/// quirk worth pinning: `Configuration::default()` carries no schema
/// version of its own. Projection: raw UTF-8 bytes of the string.
pub fn schema_version_bytes(code: u64) -> Vec<u8> {
    let s: String = match code % SCHEMA_VERSION_CASES {
        0 => AuditTrail::new(AdjudicationId::new("adj-1"), "2026-05-12T00:00:00Z").schema_version,
        1 => AuditTrail::CURRENT_SCHEMA_VERSION.to_string(),
        _ => Configuration::default().schema_version,
    };
    s.into_bytes()
}

// ---------------------------------------------------------------------------
// Family 2: enum wire spellings (29 cases)
// ---------------------------------------------------------------------------

/// Number of [`enum_wire_bytes`] cases: 5 PassName + 3 PassOutcome +
/// 8 ClarificationKind + 3 DialogueRung + 3 DialogueResponseSource +
/// 3 DialogueOutcome + 4 SearchMode.
pub const ENUM_WIRE_CASES: u64 = 29;

/// Pin every serde enum's wire spelling. Projection: the JSON
/// encoding of the variant (including quotes), as bytes.
pub fn enum_wire_bytes(code: u64) -> Vec<u8> {
    let json: String = match code % ENUM_WIRE_CASES {
        // PassName (snake_case).
        0 => serde_json::to_string(&PassName::Adj02Coverage).unwrap(),
        1 => serde_json::to_string(&PassName::Adj03PolarityModality).unwrap(),
        2 => serde_json::to_string(&PassName::Adj04RoundTrip).unwrap(),
        3 => serde_json::to_string(&PassName::Adj05Adversarial).unwrap(),
        4 => serde_json::to_string(&PassName::Adj22TypedQuantity).unwrap(),
        // PassOutcome (snake_case).
        5 => serde_json::to_string(&PassOutcome::Passed).unwrap(),
        6 => serde_json::to_string(&PassOutcome::Failed).unwrap(),
        7 => serde_json::to_string(&PassOutcome::Skipped).unwrap(),
        // ClarificationKind (snake_case).
        8 => serde_json::to_string(&ClarificationKind::UncoveredSpan).unwrap(),
        9 => serde_json::to_string(&ClarificationKind::AmbiguousPolarity).unwrap(),
        10 => serde_json::to_string(&ClarificationKind::AmbiguousModality).unwrap(),
        11 => serde_json::to_string(&ClarificationKind::RoundTripDrift).unwrap(),
        12 => serde_json::to_string(&ClarificationKind::AdversarialReading).unwrap(),
        13 => serde_json::to_string(&ClarificationKind::InheritChainUnresolved).unwrap(),
        14 => serde_json::to_string(&ClarificationKind::MissingQuantity).unwrap(),
        15 => serde_json::to_string(&ClarificationKind::Other).unwrap(),
        // DialogueRung (snake_case; note the `Rung1ReprompT` quirk).
        16 => serde_json::to_string(&DialogueRung::Rung1ReprompT).unwrap(),
        17 => serde_json::to_string(&DialogueRung::Rung2SecondOpinion).unwrap(),
        18 => serde_json::to_string(&DialogueRung::Rung3Human).unwrap(),
        // DialogueResponseSource (snake_case).
        19 => serde_json::to_string(&DialogueResponseSource::Llm).unwrap(),
        20 => serde_json::to_string(&DialogueResponseSource::Human).unwrap(),
        21 => serde_json::to_string(&DialogueResponseSource::Cached).unwrap(),
        // DialogueOutcome (snake_case).
        22 => serde_json::to_string(&DialogueOutcome::Resolved).unwrap(),
        23 => serde_json::to_string(&DialogueOutcome::Escalated).unwrap(),
        24 => serde_json::to_string(&DialogueOutcome::Abandoned).unwrap(),
        // SearchMode (PascalCase — the schema's one outlier).
        25 => serde_json::to_string(&SearchMode::FindFirst).unwrap(),
        26 => serde_json::to_string(&SearchMode::EnumerateAll).unwrap(),
        27 => serde_json::to_string(&SearchMode::AutoDetect).unwrap(),
        _ => serde_json::to_string(&SearchMode::LRAggregate).unwrap(),
    };
    json.into_bytes()
}

// ---------------------------------------------------------------------------
// Family 3: outcome union shapes (5 cases)
// ---------------------------------------------------------------------------

/// Number of [`outcome_shape_bytes`] cases.
pub const OUTCOME_SHAPE_CASES: u64 = 5;

fn sample_violation() -> Violation {
    Violation {
        node_id: NodeId::new("n-7"),
        pass_name: PassName::Adj02Coverage,
        kind: ClarificationKind::UncoveredSpan,
        detail: serde_json::json!({"span": [3, 9]}),
        triggered_dialogue_turn: Some(TurnId(2)),
        resolved: false,
    }
}

/// Pin the `kind`-tagged [`AdjudicationOutcome`] union shape per
/// variant, with fixed representative payloads. Projection: the JSON
/// encoding as bytes.
pub fn outcome_shape_bytes(code: u64) -> Vec<u8> {
    let outcome = match code % OUTCOME_SHAPE_CASES {
        0 => AdjudicationOutcome::InProgress,
        1 => AdjudicationOutcome::Resolved {
            answer: serde_json::json!({"verdict": "compliant"}),
        },
        2 => AdjudicationOutcome::ClarificationExhausted {
            unresolved: vec![sample_violation()],
        },
        3 => AdjudicationOutcome::Aborted {
            reason: "engine timeout".into(),
        },
        _ => AdjudicationOutcome::TimedOut,
    };
    serde_json::to_string(&outcome).unwrap().into_bytes()
}

// ---------------------------------------------------------------------------
// Family 4: trail round-trips (8 cases)
// ---------------------------------------------------------------------------

/// Number of [`trail_roundtrip_bytes`] cases.
pub const TRAIL_ROUNDTRIP_CASES: u64 = 8;

fn sample_document(with_extras: bool) -> Document {
    Document {
        id: DocumentId::new("doc-1"),
        name: "tsa_declaration".into(),
        received_at: "2026-05-11T08:00:00Z".into(),
        normalized_text: "1 carry-on bag.".into(),
        normalization: NormalizationRecord {
            pipeline: "plain-text-v1".into(),
            version: "1.0.0".into(),
            options: BTreeMap::from([
                ("zebra".to_string(), serde_json::json!(1)),
                ("apple".to_string(), serde_json::json!(2)),
            ]),
        },
        raw_base64: with_extras.then(|| "aGk=".to_string()),
        appended_turns: if with_extras {
            vec![AppendInfo {
                turn_id: TurnId(1),
                start_offset: 14,
                end_offset: 20,
                appended_at: "2026-05-11T09:00:00Z".into(),
            }]
        } else {
            Vec::new()
        },
    }
}

fn sample_ir_node() -> IrNode {
    IrNode {
        id: NodeId::new("n-1"),
        document_id: DocumentId::new("doc-1"),
        payload: serde_json::json!({
            "kind": "Fact",
            "term": {"functor": "carry_on", "args": [{"atom": "one"}]},
            "note": "smoke: \u{1f600}",
        }),
    }
}

fn sample_checker_result() -> CheckerResult {
    CheckerResult {
        pass_name: PassName::Adj02Coverage,
        pass_version: "0.9.0".into(),
        started_at: "2026-05-12T00:00:01Z".into(),
        completed_at: "2026-05-12T00:00:02Z".into(),
        outcome: PassOutcome::Failed,
        violations: vec![sample_violation()],
        telemetry: BTreeMap::from([("spans_checked".to_string(), serde_json::json!(42))]),
    }
}

fn sample_dialogue_turn(with_extras: bool) -> DialogueTurn {
    DialogueTurn {
        turn_id: TurnId(2),
        at: "2026-05-12T00:01:00Z".into(),
        triggering_violation: Some(0),
        rung: DialogueRung::Rung2SecondOpinion,
        question_text: "Does the span cover the bag?".into(),
        response: DialogueResponse {
            source: DialogueResponseSource::Llm,
            text: "Yes.".into(),
            actor_id: with_extras.then(|| "reviewer-9".to_string()),
            model_version: with_extras.then(|| "llama3.1:8b".to_string()),
            prompt_version: with_extras.then(|| "clarification-v1".to_string()),
            prompt_hash: with_extras.then(|| "fnv1a:0123abcd".to_string()),
        },
        outcome: DialogueOutcome::Resolved,
    }
}

fn sample_engine_artifacts(with_extras: bool) -> EngineArtifacts {
    EngineArtifacts {
        engine_version: "0.5.0".into(),
        search_mode: SearchMode::EnumerateAll,
        kb_summary: KbSummary {
            fact_count: 2,
            rule_count: 1,
            fact_ids: vec!["f0".into(), "f1".into()],
            rule_ids: vec!["r0".into()],
            all_certain: true,
        },
        proof_dag: serde_json::json!({"proofs": []}),
        formula: with_extras.then(|| BooleanFormula {
            encoding: "naive".into(),
            payload: serde_json::json!([true, false]),
            fact_vars: BTreeMap::from([("f0".to_string(), 1)]),
            rule_vars: BTreeMap::new(),
        }),
        wmc_result: with_extras.then(|| WmcResult {
            probability: 0.1,
            method: "naive".into(),
            elapsed_ms: 7,
        }),
        answer: serde_json::json!(true),
    }
}

fn sample_configuration() -> Configuration {
    Configuration {
        tagger: VersionedComponent {
            name: "tagger".into(),
            version: "1.2.0".into(),
            config: BTreeMap::new(),
        },
        trigger_taxonomy: VersionedComponent {
            name: "taxonomy".into(),
            version: "3.0.0".into(),
            config: BTreeMap::new(),
        },
        extractor_model: VersionedComponent {
            name: "extractor".into(),
            version: "llama3.1:8b".into(),
            config: BTreeMap::new(),
        },
        renderer_model: VersionedComponent {
            name: "renderer".into(),
            version: "llama3.1:8b".into(),
            config: BTreeMap::new(),
        },
        nli_model: VersionedComponent {
            name: "nli".into(),
            version: "0.4.1".into(),
            config: BTreeMap::new(),
        },
        adversary_model: VersionedComponent {
            name: "adversary".into(),
            version: "gemma4:latest".into(),
            config: BTreeMap::new(),
        },
        judge_model: VersionedComponent {
            name: "judge".into(),
            version: "llama3.1:8b".into(),
            config: BTreeMap::new(),
        },
        rendering_function: VersionedComponent {
            name: "render".into(),
            version: "2.0.0".into(),
            config: BTreeMap::new(),
        },
        coverage_strictness: "strict".into(),
        polarity_modality_strictness: "strict".into(),
        round_trip_strictness: "lax".into(),
        adversary_sample_rate: 0.25,
        escalation_policy: "human-after-rung-2".into(),
        schema_version: "ADJ07-v1".into(),
    }
}

/// Build the covering trail: every struct type present at least
/// once, `with_extras` controlling every `skip_serializing_if` arm.
fn covering_trail(with_extras: bool) -> AuditTrail {
    AuditTrail {
        adjudication_id: AdjudicationId::new("adj-1"),
        started_at: "2026-05-12T00:00:00Z".into(),
        completed_at: Some("2026-05-12T00:05:00Z".into()),
        outcome: AdjudicationOutcome::Resolved {
            answer: serde_json::json!({"verdict": "compliant"}),
        },
        documents: vec![sample_document(with_extras)],
        ir_nodes: vec![sample_ir_node()],
        checker_results: vec![sample_checker_result()],
        dialogue: vec![sample_dialogue_turn(with_extras)],
        engine_artifacts: Some(sample_engine_artifacts(with_extras)),
        configuration: sample_configuration(),
        schema_version: AuditTrail::CURRENT_SCHEMA_VERSION.to_string(),
    }
}

/// Pin full-trail JSON round-trips. Cases: 0 = fresh `new()`
/// (all empties); 1 = covering trail with extras absent (every
/// `skip_serializing_if` arm off — pins absence, never `null`);
/// 2 = covering trail with extras present; 3 = float torture
/// (`probability: 0.1`, `adversary_sample_rate: 0.25`, plus a
/// shortest-round-trip long double); 4 = unicode payload verbatim;
/// 5 = transparent newtypes (bare string / bare number wire);
/// 6 = determinism (same value twice → identical bytes, BTreeMap
/// keys sorted); 7 = engine-artifacts-absent trail (`None` engine
/// artifacts serializes explicitly — no skip attr on that field).
///
/// Projection: `[roundtrip_equal: u8, ...json_bytes]` where the flag
/// is `0x01` iff deserialize(serialize(t)) re-serializes
/// byte-identically AND compares equal to `t`.
pub fn trail_roundtrip_bytes(code: u64) -> Vec<u8> {
    let trail: AuditTrail = match code % TRAIL_ROUNDTRIP_CASES {
        0 => AuditTrail::new(AdjudicationId::new("adj-1"), "2026-05-12T00:00:00Z"),
        1 => covering_trail(false),
        2 => covering_trail(true),
        3 => {
            let mut t = covering_trail(true);
            if let Some(art) = t.engine_artifacts.as_mut() {
                if let Some(wmc) = art.wmc_result.as_mut() {
                    // Shortest-round-trip torture: 0.1 is not exact
                    // in binary; serde_json must still emit "0.1".
                    wmc.probability = 0.1;
                }
            }
            // A long double that must survive verbatim.
            t.configuration.adversary_sample_rate = 0.30000000000000004;
            t
        }
        4 => {
            let mut t = covering_trail(false);
            t.ir_nodes = vec![IrNode {
                id: NodeId::new("n-u"),
                document_id: DocumentId::new("doc-1"),
                payload: serde_json::json!({
                    "astral": "\u{1f600}",
                    "bmp": "caf\u{e9}",
                    "escapes": "quote:\" backslash:\\ newline:\n tab:\t",
                    "nested": {"arr": [1, "x", null, true]},
                }),
            }];
            t
        }
        5 => {
            let mut t = AuditTrail::new(AdjudicationId::new("adj-newtype"), "t");
            t.documents = vec![Document {
                id: DocumentId::new("doc-newtype"),
                name: "n".into(),
                received_at: "t".into(),
                normalized_text: "x".into(),
                normalization: NormalizationRecord {
                    pipeline: "p".into(),
                    version: "v".into(),
                    options: BTreeMap::new(),
                },
                raw_base64: None,
                appended_turns: vec![AppendInfo {
                    turn_id: TurnId(7),
                    start_offset: 0,
                    end_offset: 1,
                    appended_at: "t".into(),
                }],
            }];
            t.ir_nodes = vec![IrNode {
                id: NodeId::new("node-newtype"),
                document_id: DocumentId::new("doc-newtype"),
                payload: serde_json::json!(null),
            }];
            t
        }
        6 => covering_trail(true),
        _ => {
            let mut t = covering_trail(false);
            t.engine_artifacts = None;
            t
        }
    };
    let json = serde_json::to_string(&trail).unwrap();
    let back: AuditTrail = serde_json::from_str(&json).unwrap();
    let again = serde_json::to_string(&back).unwrap();
    let equal = back == trail && again == json;
    // Case 6 additionally asserts determinism directly: a second
    // serialization of the SAME value must be byte-identical (no
    // HashMap nondeterminism anywhere in the schema).
    let deterministic = serde_json::to_string(&trail).unwrap() == json;
    let flag = u8::from(equal && (code % TRAIL_ROUNDTRIP_CASES != 6 || deterministic));
    let mut out = Vec::with_capacity(json.len() + 1);
    out.push(flag);
    out.extend_from_slice(json.as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_cases_pin_stamping_and_constant() {
        assert_eq!(schema_version_bytes(0), b"ADJ07-v1");
        assert_eq!(schema_version_bytes(1), b"ADJ07-v1");
        // Quirk: Configuration::default() carries no version.
        assert_eq!(schema_version_bytes(2), b"");
        // Remainder selection.
        assert_eq!(schema_version_bytes(3), schema_version_bytes(0));
        // (2^64 - 1) mod 3 == 0.
        assert_eq!(schema_version_bytes(u64::MAX), schema_version_bytes(0));
    }

    #[test]
    fn enum_cases_are_distinct_quoted_round_trips() {
        let mut seen = std::collections::HashSet::new();
        for c in 0..ENUM_WIRE_CASES {
            let b = enum_wire_bytes(c);
            assert!(
                b.len() >= 2 && b[0] == b'"' && b[b.len() - 1] == b'"',
                "case {c}"
            );
            assert!(
                seen.insert(b.clone()),
                "duplicate wire spelling at case {c}"
            );
        }
        assert_eq!(seen.len(), ENUM_WIRE_CASES as usize);
    }

    #[test]
    fn enum_certain_spellings() {
        // Spellings certain under serde's documented rename rules
        // (plain CamelCase words, no digits or acronyms).
        assert_eq!(enum_wire_bytes(5), b"\"passed\"");
        assert_eq!(enum_wire_bytes(6), b"\"failed\"");
        assert_eq!(enum_wire_bytes(19), b"\"llm\"");
        assert_eq!(enum_wire_bytes(20), b"\"human\"");
        assert_eq!(enum_wire_bytes(25), b"\"FindFirst\"");
        assert_eq!(enum_wire_bytes(26), b"\"EnumerateAll\"");
        // Remainder selection.
        assert_eq!(enum_wire_bytes(29), enum_wire_bytes(0));
        // (2^64 - 1) mod 29 == 23 (2^28 == 1 mod 29, so
        // 2^64 == 2^8 == 256 == 24, minus 1).
        assert_eq!(enum_wire_bytes(u64::MAX), enum_wire_bytes(23));
    }

    #[test]
    fn outcome_cases_carry_kind_tags() {
        for c in 0..OUTCOME_SHAPE_CASES {
            let s = String::from_utf8(outcome_shape_bytes(c)).unwrap();
            assert!(s.contains("\"kind\":"), "case {c}: {s}");
        }
        assert!(String::from_utf8(outcome_shape_bytes(0))
            .unwrap()
            .contains("in_progress"));
        assert!(String::from_utf8(outcome_shape_bytes(4))
            .unwrap()
            .contains("timed_out"));
        assert_eq!(outcome_shape_bytes(5), outcome_shape_bytes(0));
    }

    #[test]
    fn all_trail_cases_round_trip() {
        for c in 0..TRAIL_ROUNDTRIP_CASES {
            let b = trail_roundtrip_bytes(c);
            assert_eq!(b[0], 1, "round-trip flag must be set at case {c}");
        }
        assert_eq!(trail_roundtrip_bytes(8)[1..], trail_roundtrip_bytes(0)[1..]);
    }

    #[test]
    fn skip_arms_absent_vs_present() {
        let absent = String::from_utf8(trail_roundtrip_bytes(1)).unwrap();
        for field in [
            "raw_base64",
            "appended_turns",
            "actor_id",
            "model_version",
            "prompt_version",
            "prompt_hash",
            "formula",
            "wmc_result",
        ] {
            assert!(!absent.contains(field), "absent case leaks {field}");
        }
        let present = String::from_utf8(trail_roundtrip_bytes(2)).unwrap();
        for field in [
            "raw_base64",
            "appended_turns",
            "actor_id",
            "model_version",
            "prompt_version",
            "prompt_hash",
            "formula",
            "wmc_result",
        ] {
            assert!(present.contains(field), "present case misses {field}");
        }
    }

    #[test]
    fn btreemap_keys_emit_sorted() {
        let s = String::from_utf8(trail_roundtrip_bytes(1)).unwrap();
        let apple = s.find("\"apple\"").unwrap();
        let zebra = s.find("\"zebra\"").unwrap();
        assert!(apple < zebra, "BTreeMap keys must emit sorted: {s}");
    }

    #[test]
    fn newtypes_emit_bare_values_and_floats_verbatim() {
        let s = String::from_utf8(trail_roundtrip_bytes(5)).unwrap();
        assert!(s.contains("\"adjudication_id\":\"adj-newtype\""), "{s}");
        assert!(s.contains("\"turn_id\":7"), "{s}");
        assert!(!s.contains("\"turn_id\":{"), "{s}");
        let f = String::from_utf8(trail_roundtrip_bytes(3)).unwrap();
        assert!(f.contains("\"probability\":0.1"), "{f}");
        assert!(
            f.contains("\"adversary_sample_rate\":0.30000000000000004"),
            "{f}"
        );
    }

    #[test]
    fn engine_artifacts_none_serializes_explicitly() {
        let s = String::from_utf8(trail_roundtrip_bytes(7)).unwrap();
        assert!(s.contains("\"engine_artifacts\":null"), "{s}");
    }
}
