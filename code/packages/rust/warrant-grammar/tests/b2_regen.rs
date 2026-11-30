//! D005b2 role and postcondition harness regeneration checks.
//!
//! Set `WARRANT_REGEN=1` when the reviewed generator changes to regenerate the
//! checked-in B2 harnesses. Each runtime integration target uses one generated
//! harness and therefore one observer/publication process.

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

fn generate(spec: &str, bindings: &str) -> String {
    let source = SourceDocument::admit(spec.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&source, LayoutLimits::default()).expect("layout");
    let file = parse_document(&layout, &source, ParserLimits::default()).expect("parse");
    let checked = check_warrant(&file).expect("fixture Warrant type-checks");
    let parsed_bindings = parse_evidence_bindings(bindings).expect("fixture bindings parse");
    let options = EvidenceOptions {
        package_crate: parsed_bindings.manifest.package.clone(),
        spec_path: parsed_bindings.spec.clone(),
        spec_sha256: sha256_hex(spec.as_bytes()),
        seed: parsed_bindings.seed,
        property_cases: parsed_bindings.property_cases,
        fuzz_iterations: parsed_bindings.fuzz_iterations,
        negctl_fuzz_iterations: parsed_bindings.negctl_fuzz_iterations,
        exhaustive_budget: parsed_bindings.exhaustive_budget,
        arg_types: parsed_bindings.arg_types.clone(),
        hosts: parsed_bindings.hosts.clone(),
    };
    compile_rust_evidence_harness_with_source_context(
        &file,
        &checked,
        &parsed_bindings,
        &options,
        &TableSet::NONE,
        EvidenceSourceContext {
            warrant: &source,
            bindings: bindings.as_bytes(),
        },
    )
    .unwrap_or_else(|error| panic!("harness generation refused: {error:?}"))
}

#[test]
fn checked_in_d005b2_harnesses_match_the_generator() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixtures = [
        (
            include_str!("fixtures/b2_roles.warrant"),
            include_str!("fixtures/b2_roles.bindings"),
            "tests/generated/b2_roles_evidence.rs",
        ),
        (
            include_str!("fixtures/b2_positive.warrant"),
            include_str!("fixtures/b2_positive.bindings"),
            "tests/generated/b2_positive_evidence.rs",
        ),
        (
            include_str!("fixtures/b2_roles.warrant"),
            include_str!("fixtures/b2_init_fail.bindings"),
            "tests/generated/b2_roles_init_fail_evidence.rs",
        ),
        (
            include_str!("fixtures/b2_roles.warrant"),
            include_str!("fixtures/b2_init_false.bindings"),
            "tests/generated/b2_roles_init_false_evidence.rs",
        ),
        (
            include_str!("fixtures/b2_roles.warrant"),
            include_str!("fixtures/b2_init_absent.bindings"),
            "tests/generated/b2_roles_init_absent_evidence.rs",
        ),
        (
            include_str!("fixtures/b2_init_only.warrant"),
            include_str!("fixtures/b2_init_only.bindings"),
            "tests/generated/b2_init_only_evidence.rs",
        ),
        (
            include_str!("fixtures/b2_post_only.warrant"),
            include_str!("fixtures/b2_post_only.bindings"),
            "tests/generated/b2_post_only_evidence.rs",
        ),
        (
            include_str!("fixtures/b2_nullary.warrant"),
            include_str!("fixtures/b2_nullary.bindings"),
            "tests/generated/b2_nullary_evidence.rs",
        ),
    ];

    for (spec, bindings, relative) in fixtures {
        let generated = generate(spec, bindings);
        let path = root.join(relative);
        if std::env::var_os("WARRANT_REGEN").is_some() {
            std::fs::write(&path, generated.as_bytes()).expect("write B2 generated harness");
        } else {
            let current = std::fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("{} is not checked in: {error}", path.display()));
            assert_eq!(
                current,
                generated,
                "{} is stale; rerun with WARRANT_REGEN=1",
                path.display()
            );
        }
    }
}

#[test]
fn malformed_initializer_selector_is_refused_during_generation() {
    let spec = include_str!("fixtures/b2_roles.warrant");
    let bindings = include_str!("fixtures/b2_init_malformed.bindings");
    let source = SourceDocument::admit(spec.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&source, LayoutLimits::default()).expect("layout");
    let file = parse_document(&layout, &source, ParserLimits::default()).expect("parse");
    let checked = check_warrant(&file).expect("fixture Warrant type-checks");
    let parsed_bindings = parse_evidence_bindings(bindings).expect("binding syntax is valid");
    let options = EvidenceOptions {
        package_crate: parsed_bindings.manifest.package.clone(),
        spec_path: parsed_bindings.spec.clone(),
        spec_sha256: sha256_hex(spec.as_bytes()),
        seed: parsed_bindings.seed,
        property_cases: parsed_bindings.property_cases,
        fuzz_iterations: parsed_bindings.fuzz_iterations,
        negctl_fuzz_iterations: parsed_bindings.negctl_fuzz_iterations,
        exhaustive_budget: parsed_bindings.exhaustive_budget,
        arg_types: parsed_bindings.arg_types.clone(),
        hosts: parsed_bindings.hosts.clone(),
    };
    let error = compile_rust_evidence_harness_with_source_context(
        &file,
        &checked,
        &parsed_bindings,
        &options,
        &TableSet::NONE,
        EvidenceSourceContext {
            warrant: &source,
            bindings: bindings.as_bytes(),
        },
    )
    .expect_err("missing init example must refuse generation");
    assert!(format!("{error:?}").contains("missing_initializer_example"));
}
