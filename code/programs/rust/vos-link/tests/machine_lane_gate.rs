//! VER04y section 2 / slice 8: `vos-link` reads Warrant source through the ordinary entry
//! points of `warrant-grammar` (`parse_document`, `check_warrant`, `Evaluator::new`) and
//! so refuses a `profile machine` document, with the lane diagnostic W0809, as one of its
//! existing load errors.  This is `hardware_lane_gate.rs` for the other member of the
//! hardware family: the sentence names `machine` and the lane is `rust-parse`.
//!
//! The fixture is the one shared machine document every lane test uses
//! (`code/specs/fixtures/warrant-profile-machine-v1/lane-refusal.warrant`).

use vos_link::contract_check::{run_lemma, Run};

const LANE_REFUSAL: &str =
    include_str!("../../../../specs/fixtures/warrant-profile-machine-v1/lane-refusal.warrant");

const W0809: &str = "W0809 unsupported in this lane: this document uses the `machine` profile, \
                     which only the Rust lane implements (lane: rust-parse)";

#[test]
fn a_machine_document_is_a_load_error_not_a_lemma_run() {
    let Run::Broke(message) = run_lemma(LANE_REFUSAL, "any_lemma") else {
        panic!("a machine document must not run");
    };
    assert_eq!(message, format!("the document does not parse: {W0809}"));
}

#[test]
fn the_refusal_does_not_depend_on_the_body() {
    // The gate reads the header, so a broken or hostile body gets the same answer.
    let src = "warrant m v1 profile machine\n  claim c:\n    forall (\n";
    let Run::Broke(message) = run_lemma(src, "c") else {
        panic!("refused");
    };
    assert!(message.contains(W0809), "{message}");
}

#[test]
fn the_same_text_without_the_profile_is_untouched() {
    // Control: dropping the clause gives an ordinary, runnable document.
    let src = "warrant m v1\n  claim c:\n    forall a: Bool. a == a\n";
    assert!(matches!(run_lemma(src, "c"), Run::Done(_)));
}

// ---- the D171b adapter snapshot (`src/adopter.rs`, `validate_vos_adapter_snapshot`) ----------
//
// The same checked-in writer fixture as `d171b_snapshot.rs`, with its header changed to say
// `profile machine` and nothing else: the snapshot must be refused with the W0809 sentence.

mod adopter_path {
    use coding_adventures_ca_assurance_report::evidence::{
        HostSnapshotExpectations, HostSnapshotInput,
    };
    use coding_adventures_test_bootstrap::manifest::source_tree_framing;
    use std::path::Path;
    use vos_link::adopter::{validate_vos_adapter_snapshot, VOSAdapterSnapshotInput};

    const ROOT: &str =
        "../../../packages/rust/ca-assurance-report/tests/fixtures/b2_consumer/roles_diagnostic";
    const SPEC: &str = include_str!(
        "../../../../packages/rust/ca-assurance-report/tests/fixtures/b2_consumer/roles_diagnostic/code/specs/b2_roles_subject.warrant"
    );
    const BINDINGS: &[u8] = include_bytes!(
        "../../../../packages/rust/ca-assurance-report/tests/fixtures/b2_consumer/roles_diagnostic/code/packages/rust/b2_roles_subject/evidence.bindings"
    );
    const TEST_MANIFEST: &[u8] = include_bytes!(
        "../../../../packages/rust/ca-assurance-report/tests/fixtures/b2_consumer/roles_diagnostic/code/packages/rust/b2_roles_subject/evidence/test-manifest.json"
    );

    fn run(spec: &str) -> Result<(), String> {
        // Re-pin the manifest's SHA-256 to the bytes under test, so the first thing that
        // can object is the document itself.
        let old = coding_adventures_sha256::sha256_hex(SPEC.as_bytes());
        let new = coding_adventures_sha256::sha256_hex(spec.as_bytes());
        let manifest = String::from_utf8(TEST_MANIFEST.to_vec())
            .unwrap()
            .replace(&old, &new);
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(ROOT)
            .canonicalize()
            .unwrap();
        let frame =
            source_tree_framing(&root.join("code/packages/rust/b2_roles_subject/src")).unwrap();
        validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::from_host_snapshot(
            HostSnapshotInput {
                package_id: "rust/b2_roles_subject",
                expected_spec_path: "code/specs/b2_roles_subject.warrant",
                spec_bytes: spec.as_bytes(),
                bindings_bytes: Some(BINDINGS),
                source_frame: &frame,
                test_manifest: manifest.as_bytes(),
                expected: HostSnapshotExpectations::default(),
            },
        ))
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    #[test]
    fn the_adapter_snapshot_refuses_a_machine_spec_with_the_lane_sentence() {
        // Control: the unchanged fixture is accepted.
        run(SPEC).expect("the checked-in fixture is a valid snapshot");
        let header = SPEC
            .lines()
            .find(|l| l.starts_with("warrant "))
            .expect("header");
        let machine = SPEC.replacen(header, &format!("{header} profile machine"), 1);
        assert_ne!(machine, SPEC);
        let message = run(&machine).expect_err("a machine spec must not be adopted");
        // The host validation (ca-assurance-report) prints the parser error as a debug
        // value (code, kind, span), which does not carry the profile word, so this path
        // cannot tell `machine` from `hardware`; the exact text is pinned instead.
        assert_eq!(
            message,
            "D171a host validation: evidence error: spec parse: ParserError { code: \"W0809\", kind: UnsupportedLane, span: None }"
        );
    }
}
