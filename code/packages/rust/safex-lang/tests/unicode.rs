//! `src/unicode_tables.rs` is generated from `regex-syntax`'s Unicode data.
//! This keeps the two the same, so an update of the dependency is noticed.

use safex_lang::ast::NamedSet;
use safex_lang::sets::named;

fn property(pattern: &str) -> Vec<(u32, u32)> {
    let hir = regex_syntax::parse(pattern).expect("a known property");
    match hir.kind() {
        regex_syntax::hir::HirKind::Class(regex_syntax::hir::Class::Unicode(c)) => c
            .ranges()
            .iter()
            .map(|r| (u32::from(r.start()), u32::from(r.end())))
            .collect(),
        other => panic!("not a class: {other:?}"),
    }
}

#[test]
fn letter_tables_match() {
    assert_eq!(named(NamedSet::Letter), property(r"\p{L}"));
    assert_eq!(named(NamedSet::UppercaseLetter), property(r"\p{Lu}"));
    assert_eq!(named(NamedSet::LowercaseLetter), property(r"\p{Ll}"));
    assert_eq!(
        named(NamedSet::UnicodeWhitespace),
        property(r"\p{White_Space}")
    );
}
