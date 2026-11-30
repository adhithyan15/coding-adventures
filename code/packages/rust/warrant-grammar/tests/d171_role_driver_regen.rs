//! Regeneration check for a source-role operation coexisting with a WX-F driver.

use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::parse_evidence_bindings;
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::state_roles::EvidenceSourceContext;
use coding_adventures_warrant_grammar::evidence::{
    compile_rust_evidence_harness_with_source_context, EvidenceOptions, TableSet,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

const SPEC: &str = include_str!("fixtures/d171_role_driver.warrant");
const BINDINGS: &str = include_str!("fixtures/d171_role_driver.bindings");
const GENERATED: &str = "tests/generated/d171_role_driver_evidence.rs";

fn generate() -> String {
    let source = SourceDocument::admit(SPEC.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&source, LayoutLimits::default()).expect("layout");
    let file = parse_document(&layout, &source, ParserLimits::default()).expect("parse");
    let checked = check_warrant(&file).expect("mixed Warrant fixture typechecks");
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
    compile_rust_evidence_harness_with_source_context(
        &file,
        &checked,
        &bindings,
        &options,
        &TableSet::NONE,
        EvidenceSourceContext {
            warrant: &source,
            bindings: BINDINGS.as_bytes(),
        },
    )
    .expect("source-role plus driver harness generates")
}

#[test]
fn checked_in_mixed_role_driver_harness_matches_generator() {
    let generated = generate();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(GENERATED);
    if std::env::var("WARRANT_REGEN").is_ok() {
        std::fs::write(path, generated).expect("write generated harness");
        return;
    }
    let actual = std::fs::read_to_string(path).expect("generated harness exists");
    assert_eq!(actual, generated, "rerun with WARRANT_REGEN=1");
}
