//! Regeneration checks for the compiled D005b1 observer-composition fixtures.
//!
//! `WARRANT_REGEN=1 cargo test -p coding_adventures_warrant_grammar --test b1_regen`
//! writes the four harnesses. Each runtime fixture includes exactly one generated
//! observer harness in its own integration-test binary.

use std::path::Path;

use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::parse_evidence_bindings;
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::{
    compile_rust_evidence_harness_with_tables, load_document_tables, EvidenceOptions, TableSet,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

fn generate(spec: &str, binding_text: &str) -> (String, Vec<(String, Vec<u8>)>) {
    let doc = SourceDocument::admit(spec.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_document(&layout, &doc, ParserLimits::default()).expect("parse");
    let checked = check_warrant(&file).expect("fixture must type-check");
    let bindings = parse_evidence_bindings(binding_text).expect("fixture bindings parse");
    let fixtures_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let tables = load_document_tables(&file, &fixtures_root).expect("fixture tables load");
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
    let table_set = TableSet {
        dir: "tests/generated/tables",
        tables: &tables,
    };
    let harness =
        compile_rust_evidence_harness_with_tables(&file, &checked, &bindings, &options, &table_set)
            .expect("fixture generation");
    let table_copies = table_set
        .files()
        .into_iter()
        .map(|(path, bytes)| (path, bytes.to_vec()))
        .collect();
    (harness, table_copies)
}

#[test]
fn checked_in_d005b1_harnesses_match_the_generator() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixtures = [
        (
            include_str!("fixtures/b1_tuple.warrant"),
            include_str!("fixtures/b1_tuple.bindings"),
            "tests/generated/b1_tuple_evidence.rs",
        ),
        (
            include_str!("fixtures/b1_bytes.warrant"),
            include_str!("fixtures/b1_bytes.bindings"),
            "tests/generated/b1_bytes_evidence.rs",
        ),
        (
            include_str!("fixtures/b1_list.warrant"),
            include_str!("fixtures/b1_list.bindings"),
            "tests/generated/b1_list_evidence.rs",
        ),
        (
            include_str!("fixtures/b1_cross.warrant"),
            include_str!("fixtures/b1_cross.bindings"),
            "tests/generated/b1_cross_evidence.rs",
        ),
    ];

    for (spec, bindings, relative) in fixtures {
        let (generated, tables) = generate(spec, bindings);
        let path = root.join(relative);
        if std::env::var_os("WARRANT_REGEN").is_some() {
            std::fs::write(&path, generated.as_bytes()).expect("write generated fixture");
        } else {
            let current = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{} is not checked in: {e}", path.display()));
            assert_eq!(
                current,
                generated,
                "{} is stale; rerun with WARRANT_REGEN=1",
                path.display()
            );
        }
        for (relative, bytes) in tables {
            let path = root.join(&relative);
            if std::env::var_os("WARRANT_REGEN").is_some() {
                std::fs::create_dir_all(path.parent().expect("table parent"))
                    .expect("create generated table directory");
                std::fs::write(&path, bytes).expect("write generated table copy");
            } else {
                let current = std::fs::read(&path)
                    .unwrap_or_else(|e| panic!("{} is not checked in: {e}", path.display()));
                assert_eq!(
                    current,
                    bytes,
                    "{} is stale; rerun with WARRANT_REGEN=1",
                    path.display()
                );
            }
        }
    }
}
