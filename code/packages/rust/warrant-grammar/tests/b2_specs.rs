//! D005b2 source-level fixture admission, independent of generated observer code.

use coding_adventures_warrant_grammar::checker::check_warrant;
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
fn b2_role_and_positive_bundle_specs_are_admitted() {
    for (name, spec) in [
        ("roles", include_str!("fixtures/b2_roles.warrant")),
        (
            "positive",
            include_str!("fixtures/b2_positive.warrant"),
        ),
    ] {
        parse_and_check(name, spec);
    }
}
