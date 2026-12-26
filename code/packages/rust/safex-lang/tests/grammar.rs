//! The grammar files are the syntax. These tests keep the generated tables in
//! step with them and keep every token pattern linear (CWE-1333).

use grammar_tools::compiler::{compile_parser_grammar, compile_token_grammar};
use grammar_tools::parser_grammar::parse_parser_grammar;
use grammar_tools::token_grammar::parse_token_grammar;
use regex_syntax::hir::{Class, Hir, HirKind};

const TOKENS: &str = include_str!("../../../../grammars/safex/safex.tokens");
const GRAMMAR: &str = include_str!("../../../../grammars/safex/safex.grammar");

/// Regenerate with `SAFEX_REGENERATE=1 cargo test -p safex-lang --test grammar`.
fn same_as_file(name: &str, generated: &str, committed: &str) {
    if std::env::var_os("SAFEX_REGENERATE").is_some() {
        let path = format!("{}/src/{name}", env!("CARGO_MANIFEST_DIR"));
        std::fs::write(path, generated).expect("write");
        return;
    }
    // A Windows checkout may hold CRLF.
    assert_eq!(
        generated.replace("\r\n", "\n").trim_end(),
        committed.replace("\r\n", "\n").trim_end(),
        "src/{name} is stale; regenerate it"
    );
}

#[test]
fn generated_tables_match_the_grammar_files() {
    let tokens = parse_token_grammar(TOKENS).expect("safex.tokens");
    let grammar = parse_parser_grammar(GRAMMAR).expect("safex.grammar");
    same_as_file(
        "_tokens.rs",
        &compile_token_grammar(&tokens, "safex.tokens"),
        include_str!("../src/_tokens.rs"),
    );
    same_as_file(
        "_grammar.rs",
        &compile_parser_grammar(&grammar, "safex.grammar"),
        include_str!("../src/_grammar.rs"),
    );
}

#[test]
fn the_two_grammars_agree() {
    let tokens = parse_token_grammar(TOKENS).expect("safex.tokens");
    let grammar = parse_parser_grammar(GRAMMAR).expect("safex.grammar");
    let issues = grammar_tools::cross_validator::cross_validate(&tokens, &grammar);
    let errors: Vec<_> = issues
        .iter()
        .filter(|i| !i.contains("Warning") && !i.contains("warning"))
        .collect();
    println!("{issues:?}");
    assert!(errors.is_empty(), "{errors:?}");
}

/// The characters a match of `hir` can begin with, and whether it can be empty.
fn first(hir: &Hir) -> (Vec<(u32, u32)>, bool) {
    match hir.kind() {
        HirKind::Empty | HirKind::Look(_) => (Vec::new(), true),
        HirKind::Literal(l) => {
            let c = std::str::from_utf8(&l.0)
                .ok()
                .and_then(|s| s.chars().next());
            (
                c.map(|c| vec![(c.into(), c.into())]).unwrap_or_default(),
                false,
            )
        }
        HirKind::Class(Class::Unicode(c)) => (
            c.ranges()
                .iter()
                .map(|r| (r.start().into(), r.end().into()))
                .collect(),
            false,
        ),
        HirKind::Class(Class::Bytes(c)) => (
            c.ranges()
                .iter()
                .map(|r| (r.start().into(), r.end().into()))
                .collect(),
            false,
        ),
        HirKind::Repetition(r) => {
            let (f, empty) = first(&r.sub);
            (f, empty || r.min == 0)
        }
        HirKind::Capture(c) => first(&c.sub),
        HirKind::Concat(parts) => {
            let mut all = Vec::new();
            for p in parts {
                let (f, empty) = first(p);
                all.extend(f);
                if !empty {
                    return (all, false);
                }
            }
            (all, true)
        }
        HirKind::Alternation(parts) => {
            let each: Vec<_> = parts.iter().map(first).collect();
            (
                each.iter().flat_map(|(f, _)| f.clone()).collect(),
                each.iter().any(|(_, e)| *e),
            )
        }
    }
}

fn overlap(a: &[(u32, u32)], b: &[(u32, u32)]) -> bool {
    a.iter().any(|x| b.iter().any(|y| x.0 <= y.1 && y.0 <= x.1))
}

/// Why a pattern might backtrack badly, if it might. Deliberately strict: no
/// repetition inside a repetition, a repeated alternation must be decided by
/// its first character, and two neighbouring repetitions must not share one.
fn risk(hir: &Hir, repeated: bool) -> Option<&'static str> {
    match hir.kind() {
        HirKind::Repetition(r) => {
            let many = r.max.is_none_or(|m| m > 1);
            if repeated && many {
                return Some("nested repetition");
            }
            risk(&r.sub, repeated || many)
        }
        HirKind::Capture(c) => risk(&c.sub, repeated),
        HirKind::Alternation(parts) => {
            if repeated {
                for (i, a) in parts.iter().enumerate() {
                    for b in &parts[i + 1..] {
                        if overlap(&first(a).0, &first(b).0) || first(a).1 {
                            return Some("ambiguous repeated alternation");
                        }
                    }
                }
            }
            parts.iter().find_map(|p| risk(p, repeated))
        }
        HirKind::Concat(parts) => {
            for pair in parts.windows(2) {
                let unbounded =
                    |h: &Hir| matches!(h.kind(), HirKind::Repetition(r) if r.max.is_none());
                if unbounded(&pair[0]) && overlap(&first(&pair[0]).0, &first(&pair[1]).0) {
                    return Some("adjacent overlapping repetition");
                }
            }
            parts.iter().find_map(|p| risk(p, repeated))
        }
        _ => None,
    }
}

#[test]
fn every_token_pattern_is_linear() {
    let tokens = parse_token_grammar(TOKENS).expect("safex.tokens");
    let mut checked = 0;
    for d in tokens.definitions.iter().chain(&tokens.skip_definitions) {
        if !d.is_regex {
            continue;
        }
        checked += 1;
        let hir = regex_syntax::parse(&d.pattern).expect("a valid pattern");
        assert_eq!(risk(&hir, false), None, "{}: {}", d.name, d.pattern);
    }
    assert!(checked >= 4, "{checked}");
}

/// Negative control: the check must refuse the classic bad shapes.
#[test]
fn the_linearity_check_can_fail() {
    for bad in [
        "(a+)+",
        "(a|ab)*",
        "(?:ab|a)*c",
        "(a*b*)*",
        "a+a+",
        "\"(\\\\.|[^\"])*\"",
    ] {
        let hir = regex_syntax::parse(bad).expect("valid");
        assert!(risk(&hir, false).is_some(), "{bad} passed");
    }
}
