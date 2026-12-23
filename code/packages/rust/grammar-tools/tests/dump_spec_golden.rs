//! Byte-for-byte golden tests for the language-spec dump.
//!
//! The files in `tests/dump_spec_golden/` were written by the earlier
//! `serde_json` implementation, before the dependency was removed.  They are
//! the contract: a downstream tool that reads (or diffs) a `.spec.json` must
//! see the same bytes.  `serde_json` writes no trailing newline, and neither
//! do these files.
//!
//! * `twig.*`: a frozen copy of the Twig grammar, the one language that has a
//!   dump binary.  It is a copy so that editing Twig does not break this test.
//! * `escapes.*`: metadata made of every control character, quotes,
//!   backslashes and non-ASCII text, plus empty lists.

use grammar_tools::dump_spec::{dump_language_spec, SpecMetadata};
use grammar_tools::parser_grammar::parse_parser_grammar;
use grammar_tools::token_grammar::parse_token_grammar;

#[test]
fn twig_dump_matches_the_golden_bytes() {
    let tokens = parse_token_grammar(include_str!("dump_spec_golden/twig.tokens")).unwrap();
    let grammar = parse_parser_grammar(include_str!("dump_spec_golden/twig.grammar")).unwrap();
    let meta = SpecMetadata {
        language_id: "twig".into(),
        language_name: "Twig".into(),
        file_extensions: vec!["twig".into(), "tw".into()],
        line_comment: ";".into(),
        declaration_rules: vec!["define".into(), "module_form".into()],
        ..Default::default()
    };
    let spec = dump_language_spec(&tokens, Some(&grammar), &meta);
    assert_eq!(
        spec.to_json_pretty(),
        include_str!("dump_spec_golden/twig.pretty.json")
    );
    assert_eq!(
        spec.to_json(),
        include_str!("dump_spec_golden/twig.compact.json")
    );
}

#[test]
fn escaped_strings_match_the_golden_bytes() {
    // U+0000..=U+0020, then the characters that are easy to get wrong.
    let nasty: String = (0u32..0x21)
        .filter_map(char::from_u32)
        .chain("\"\\/\u{7f}\u{85}\u{e9}\u{20ac}\u{2028}\u{2029}\u{feff}\u{1f600}".chars())
        .collect();
    let meta = SpecMetadata {
        language_id: nasty.clone(),
        language_name: nasty.clone(),
        file_extensions: vec![nasty.clone(), String::new()],
        line_comment: nasty.clone(),
        block_comment_start: "/*".into(),
        block_comment_end: nasty.clone(),
        declaration_rules: vec![nasty],
    };
    let tokens = parse_token_grammar(include_str!("dump_spec_golden/minimal.tokens")).unwrap();
    let spec = dump_language_spec(&tokens, None, &meta);
    assert_eq!(
        spec.to_json_pretty(),
        include_str!("dump_spec_golden/escapes.pretty.json")
    );
    assert_eq!(
        spec.to_json(),
        include_str!("dump_spec_golden/escapes.compact.json")
    );
}
