//! D021a compiled fixture generation and drift check.

use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::parse_evidence_bindings;
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::{compile_rust_evidence_harness, EvidenceOptions};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

const SPEC: &str = include_str!("fixtures/d021a.warrant");
const BINDINGS: &str = include_str!("fixtures/d021a.bindings");
const GENERATED: &str = "tests/generated/d021a_evidence.rs";

fn generate_from(
    spec: &str,
    binding_text: &str,
) -> Result<String, coding_adventures_warrant_grammar::codegen::CodegenError> {
    let doc = SourceDocument::admit(spec.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    let checked = check_warrant(&file).unwrap();
    let bindings = parse_evidence_bindings(binding_text).unwrap();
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
    compile_rust_evidence_harness(&file, &checked, &bindings, &options)
}

fn generate() -> String {
    generate_from(SPEC, BINDINGS).unwrap()
}

#[test]
fn checked_in_d021a_harness_matches_generator() {
    let generated = generate();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(GENERATED);
    if std::env::var_os("WARRANT_REGEN").is_some() {
        std::fs::write(path, generated).unwrap();
    } else {
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            generated,
            "D021a fixture is stale; rerun with WARRANT_REGEN=1"
        );
    }
}

#[test]
fn drop_state_update_rejects_same_layout_but_distinct_nominal_record() {
    use coding_adventures_warrant_grammar::codegen::DiagnosticCode;
    let spec = format!(
        "{}\n  record Other(flag: Bool, first: I16, last: I16)\n  op mismatched(s: Other) -> (Bool, Cell)\n  labels mismatched:\n    s public\n",
        SPEC.trim_end()
    );
    let bindings = format!(
        "{}\nstruct Other path=d021a_subject::Other fields=flag:bool,first:i16,last:i16\nop mismatched export=other_step args=Other ret=(bool,Cell) faults=drop-state-update\n",
        BINDINGS.trim_end()
    );
    let error =
        generate_from(&spec, &bindings).expect_err("nominally different state types are refused");
    assert_eq!(error.code, DiagnosticCode::W0701);
    assert!(
        format!("{error:?}").contains("drop-state-update"),
        "{error:?}"
    );
}

#[test]
fn predecessor_payloads_refuse_unsupported_aggregates_at_generation() {
    use coding_adventures_warrant_grammar::codegen::DiagnosticCode;
    let spec = SPEC.replace(
        "Ready(value: I16, count: U16)",
        "Ready(value: Bytes, count: U16)",
    );
    let bindings = BINDINGS.replace("Ready(value:i16,count:u16)", "Ready(value:bytes,count:u16)");
    let error =
        generate_from(&spec, &bindings).expect_err("Bytes predecessor payload is unsupported");
    assert_eq!(error.code, DiagnosticCode::W0701);
    assert!(
        format!("{error:?}").contains("tuple1-wrong-ctor"),
        "{error:?}"
    );
}
