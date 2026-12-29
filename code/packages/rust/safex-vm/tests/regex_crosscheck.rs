//! # Cross-check against the `regex` crate
//!
//! Leftmost-first (the `regex` crate) and leftmost-longest (SafeX) can report
//! different spans, but they always agree on **whether** there is a match. So
//! the yes/no answer is compared, with the pattern written out in regex
//! syntax. `(?mR)` gives `^` and `$` the same CR LF rules as the safex line
//! family. `each line` is left out: regex has no way to stop a body from
//! consuming across lines.

mod support;

use safex_vm::ir::{NodeId, PositionKind};
use safex_vm::{CheckedPattern, Extent, Limits, NodeKind, Pattern};
use support::generate::Gen;
use support::structured::Structured;

const SEED: u64 = 0x5AFE_2100_0002;
const CASES: u64 = 5_000;

fn escape(c: u32) -> String {
    format!("\\x{{{c:X}}}")
}

/// Recursion is fine here: generated trees are at most four deep.
fn render(pattern: &Pattern, node: NodeId) -> String {
    let all = |c: &[NodeId], sep: &str| {
        let parts: Vec<String> = c.iter().map(|&n| render(pattern, n)).collect();
        format!("(?:{})", parts.join(sep))
    };
    match &pattern.nodes[node.0].kind {
        NodeKind::Literal { text, .. } => text.chars().map(|c| escape(c.into())).collect(),
        NodeKind::Set { ranges } => {
            let body: String = ranges
                .iter()
                .map(|&(a, b)| format!("{}-{}", escape(a), escape(b)))
                .collect();
            format!("[{body}]")
        }
        NodeKind::Seq(c) => all(c, ""),
        NodeKind::Choice(c) => all(c, "|"),
        NodeKind::Repeat {
            child, min, max, ..
        } => {
            let max = max.map(|m| m.to_string()).unwrap_or_default();
            format!("(?:{}){{{min},{max}}}", render(pattern, *child))
        }
        NodeKind::Capture { child, .. } => format!("(?:{})", render(pattern, *child)),
        NodeKind::Position(kind) => match kind {
            PositionKind::StartOfText => r"(?:\A)",
            PositionKind::EndOfText => r"(?:\z)",
            PositionKind::StartOfLine(_) => "(?mR:^)",
            PositionKind::EndOfLine(_) => "(?mR:$)",
            other => panic!("{other:?}"),
        }
        .to_owned(),
        NodeKind::ScanUpTo { .. } | NodeKind::Context { .. } => panic!("not generated here"),
        NodeKind::SameText { .. } | NodeKind::Nested { .. } => panic!("not generated here"),
        NodeKind::Intersect(_) | NodeKind::Except { .. } => {
            panic!("not generated here")
        }
        NodeKind::NotInM1(kind) => panic!("{kind:?}"),
    }
}

#[test]
fn is_match_agrees_with_the_regex_crate() {
    let mut compared = 0;
    let mut matched = 0;
    for index in 0..CASES {
        let mut g = Gen::new(SEED + index);
        let (pattern, _) = support::compile_either(g.pattern());
        let body = render(&pattern, pattern.root);
        let source = match pattern.extent {
            Extent::WholeText => format!(r"\A(?:{body})\z"),
            Extent::AtStart => format!(r"\A(?:{body})"),
            Extent::Search => body,
            Extent::EachLine(_) => continue,
        };
        let theirs = regex::Regex::new(&source).expect("rendered regex is valid");
        let ours = CheckedPattern::compile(&pattern, Limits::default()).expect("valid IR");
        let mut structured = Structured::new(SEED ^ index);
        for round in 0..4_u64 {
            let text = if round.is_multiple_of(2) {
                g.text()
            } else {
                structured.input(&pattern)
            };
            let answer = theirs.is_match(&text);
            assert_eq!(
                ours.is_match(&text),
                Ok(answer),
                "seed {SEED:#x} case {index}: {source} on {text:?}"
            );
            compared += 1;
            matched += u64::from(answer);
        }
    }
    println!("seed {SEED:#x}: {compared} comparisons, {matched} matches");
    assert!(compared > CASES * 2 && matched > compared / 5 && matched < compared);
}
