//! Regeneration check for the ordinary-example D202b fixture.

use std::path::Path;

use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::parse_evidence_bindings;
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::{EvidenceOptions, compile_rust_evidence_harness};
use coding_adventures_warrant_grammar::layout::{LayoutLimits, capture_layout};
use coding_adventures_warrant_grammar::parser::{ParserLimits, parse_document};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

const SPEC: &str = include_str!("fixtures/d202b_examples.warrant");
const BINDINGS: &str = include_str!("fixtures/d202b_examples.bindings");
const GENERATED: &str = "tests/generated/d202b_examples_evidence.rs";

fn generate() -> String {
    let source = SourceDocument::admit(SPEC.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&source, LayoutLimits::default()).expect("layout");
    let file = parse_document(&layout, &source, ParserLimits::default()).expect("parse");
    let checked = check_warrant(&file).expect("fixture must type-check");
    let bindings = parse_evidence_bindings(BINDINGS).expect("bindings parse");
    let options = EvidenceOptions {
        package_crate: bindings.manifest.package.clone(),
        spec_path: bindings.spec.clone(),
        spec_sha256: sha256_hex(SPEC.as_bytes()),
        seed: bindings.seed,
        property_cases: bindings.property_cases,
        fuzz_iterations: bindings.fuzz_iterations,
        negctl_fuzz_iterations: bindings.negctl_fuzz_iterations,
        exhaustive_budget: bindings.exhaustive_budget,
        arg_types: bindings.arg_types.clone(),
        hosts: bindings.hosts.clone(),
    };
    compile_rust_evidence_harness(&file, &checked, &bindings, &options)
        .expect("fixture generation succeeds")
}

#[test]
fn checked_in_d202b_examples_harness_matches_generator() {
    let generated = generate();
    assert!(
        generated.contains(
            "fn __warrant_d202_example_classify(value: V) -> ::std::option::Option<bool>"
        )
    );
    assert!(generated.contains("fn __warrant_d202_example_eval_echo_panics_first("));
    assert!(!generated.contains("fn eval_example_echo_panics_first("));
    assert!(generated.contains(
        "fn neg_ex_echo_panics_first(target_op: &'static str, fault: Fault) -> ::std::option::Option<bool>"
    ));
    assert!(generated.contains("eval_example_echo_panics_first(p0)"));
    assert!(!generated.contains("enum MemberDetection"));
    // This fixture has one required lemma but no typed subject claim. Example
    // attribution must not enable the exhaustive/property/fuzz campaign block.
    assert!(generated.contains("CLAIM_CLOSED_TRUE"));
    assert!(!generated.contains("enum CaseEvaluation"));
    assert!(!generated.contains("fn claim_closed_true_exh_case"));

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(GENERATED);
    if std::env::var_os("WARRANT_REGEN").is_some() {
        std::fs::write(path, generated).expect("write generated D202b examples harness");
    } else {
        let actual = std::fs::read_to_string(path).expect("generated fixture exists");
        assert_eq!(actual, generated, "rerun with WARRANT_REGEN=1");
    }
}
