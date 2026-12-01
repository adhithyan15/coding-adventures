//! Regeneration parity for the ordinary-example target participation fixture.

use std::path::Path;

use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::parse_evidence_bindings;
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::{EvidenceOptions, compile_rust_evidence_harness};
use coding_adventures_warrant_grammar::layout::{LayoutLimits, capture_layout};
use coding_adventures_warrant_grammar::parser::{ParserLimits, parse_document};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

const SPEC: &str = include_str!("fixtures/d202b_participation.warrant");
const BINDINGS: &str = include_str!("fixtures/d202b_participation.bindings");
const GENERATED: &str = "tests/generated/d202b_participation_evidence.rs";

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
fn checked_in_participation_harness_matches_generator() {
    let generated = generate();
    assert!(generated.contains("neg_ex_combined_left_then_right"));
    assert!(generated.contains("neg_ex_right_detect_before_skip"));
    assert!(generated.contains("neg_ex_right_detect_after_skip"));
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(GENERATED);
    if std::env::var_os("WARRANT_REGEN").is_some() {
        std::fs::write(path, generated).expect("write generated participation harness");
    } else {
        let actual = std::fs::read_to_string(path).expect("generated fixture exists");
        assert_eq!(actual, generated, "rerun with WARRANT_REGEN=1");
    }
}
