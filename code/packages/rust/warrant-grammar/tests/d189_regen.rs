//! D189's generated pair-operation harness stays byte-for-byte tied to its checked source.

use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::parse_evidence_bindings;
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::{compile_rust_evidence_harness, EvidenceOptions};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

const SPEC: &str = include_str!("fixtures/d189.warrant");
const BINDINGS: &str = include_str!("fixtures/d189.bindings");
const GENERATED: &str = "tests/generated/d189_evidence.rs";

fn generate() -> String {
    let doc = SourceDocument::admit(SPEC.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    let checked = check_warrant(&file).unwrap();
    let bindings = parse_evidence_bindings(BINDINGS).unwrap();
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
    compile_rust_evidence_harness(&file, &checked, &bindings, &options).unwrap()
}

#[test]
fn checked_in_d189_harness_matches_the_real_writer() {
    let generated = generate();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(GENERATED);
    if std::env::var_os("WARRANT_REGEN").is_some() {
        std::fs::write(path, generated).unwrap();
    } else {
        assert_eq!(std::fs::read_to_string(path).unwrap(), generated);
    }
}

#[test]
fn tuple_last_fault_writer_rejects_a_one_numeric_field_state_record() {
    let spec = SPEC
        .replace("record Impl(x: U8, choice: U8)", "record Impl(choice: U8)")
        .replace("Impl(1u8, 7u8)", "Impl(7u8)")
        .replace("Impl(1u8, 9u8)", "Impl(9u8)");
    let bindings_text = BINDINGS.replace("fields=x:u8,choice:u8", "fields=choice:u8");
    let doc = SourceDocument::admit(spec.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    let checked = check_warrant(&file).unwrap();
    let bindings = parse_evidence_bindings(&bindings_text).unwrap();
    let options = EvidenceOptions {
        package_crate: bindings.manifest.package.clone(),
        spec_path: bindings.spec.clone(),
        spec_sha256: sha256_hex(spec.as_bytes()),
        seed: bindings.seed,
        property_cases: bindings.property_cases,
        fuzz_iterations: bindings.fuzz_iterations,
        negctl_fuzz_iterations: bindings.negctl_fuzz_iterations,
        exhaustive_budget: bindings.exhaustive_budget,
        arg_types: bindings.arg_types.clone(),
        hosts: bindings.hosts.clone(),
    };
    let error = compile_rust_evidence_harness(&file, &checked, &bindings, &options)
        .expect_err("the advertised tuple fault requires two numeric state fields");
    assert!(
        error.to_string().contains("tuple1-field-flip-last"),
        "{error}"
    );
}
