//! D005b1 fixture syntax and binding admission, independent of generated code.

use coding_adventures_warrant_grammar::binding::parse_evidence_bindings;
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::load_document_tables;
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

fn parse_and_check(name: &str, spec: &str) {
    let source = SourceDocument::admit(spec.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&source, LayoutLimits::default()).expect("layout");
    let document = parse_document(&layout, &source, ParserLimits::default())
        .unwrap_or_else(|error| panic!("{name}: parse: {error:?}"));
    check_warrant(&document).unwrap_or_else(|error| panic!("{name}: type-check: {error:?}"));
}

#[test]
fn b1_fixture_specs_and_bindings_are_admitted() {
    for (name, spec, bindings) in [
        (
            "tuple",
            include_str!("fixtures/b1_tuple.warrant"),
            include_str!("fixtures/b1_tuple.bindings"),
        ),
        (
            "bytes",
            include_str!("fixtures/b1_bytes.warrant"),
            include_str!("fixtures/b1_bytes.bindings"),
        ),
        (
            "list",
            include_str!("fixtures/b1_list.warrant"),
            include_str!("fixtures/b1_list.bindings"),
        ),
        (
            "cross",
            include_str!("fixtures/b1_cross.warrant"),
            include_str!("fixtures/b1_cross.bindings"),
        ),
    ] {
        parse_and_check(name, spec);
        parse_evidence_bindings(bindings)
            .unwrap_or_else(|error| panic!("{name}: bindings: {error:?}"));
    }
}

#[test]
fn tuple_panic_table_has_a_valid_pin_and_one_row() {
    let spec = include_str!("fixtures/b1_tuple.warrant");
    let source = SourceDocument::admit(spec.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&source, LayoutLimits::default()).expect("layout");
    let document = parse_document(&layout, &source, ParserLimits::default()).expect("parse");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let tables = load_document_tables(&document, &root).expect("pinned panic table loads");
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].rows.len(), 1);
}
