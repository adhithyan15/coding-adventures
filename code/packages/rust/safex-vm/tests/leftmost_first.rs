//! # Leftmost-first, against the `regex` crate
//!
//! Under `match: leftmost-first` the first branch that can lead to a match
//! wins, and a greedy repetition goes round again before it leaves. That is
//! what the `regex` crate does, so generated patterns are rendered for both
//! and every match and capture compared.
//!
//! `text up to` and windows have no faithful rendering there (a lazy `.*?`
//! may run on to a later stop; the crate has no look-around), so they are left
//! out here and are covered by their own tests.

#[allow(dead_code)]
#[path = "support/smith.rs"]
mod smith;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use safex_vm::ir::{
    AmbiguityPolicy, LineFamily, MatchPolicy, NodeId, NodeKind, Pattern, PositionKind,
};
use safex_vm::{AmbiguityAnalysis, CheckedPattern, Extent, Ir, Limits, Operation};
use smith::{feature, Choices, Config};

const SEED: u64 = 0x5AFE_2100_0009;
const CASES: u64 = 30_000;

struct Seeded(SplitMix64);

impl Choices for Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0.bounded(n)
    }
}

fn first(mut p: Pattern) -> Pattern {
    p.policies.match_policy = MatchPolicy::LeftmostFirst;
    p.policies.ambiguity = AmbiguityPolicy::Report;
    p
}

fn escape(c: u32) -> String {
    format!("\\x{{{c:x}}}")
}

/// The pattern in the crate's syntax. Captures become groups, in the order of
/// their nodes in the arena, which is their order here too.
fn render(pattern: &Pattern, node: NodeId) -> String {
    let all = |c: &[NodeId], sep: &str| {
        let parts: Vec<String> = c.iter().map(|&n| render(pattern, n)).collect();
        format!("(?:{})", parts.join(sep))
    };
    match &pattern.nodes[node.0].kind {
        NodeKind::Literal { text, .. } => {
            let body: String = text.chars().map(|c| escape(c.into())).collect();
            format!("(?:{body})")
        }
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
        NodeKind::Capture { child, .. } => format!("({})", render(pattern, *child)),
        NodeKind::Position(kind) => match kind {
            PositionKind::StartOfText => r"(?:\A)",
            PositionKind::EndOfText => r"(?:\z)",
            PositionKind::StartOfLine(_) => "(?mR:^)",
            PositionKind::EndOfLine(_) => "(?mR:$)",
            PositionKind::WordBoundary => r"(?-u:\b)",
            PositionKind::NotWordBoundary => r"(?-u:\B)",
            other => panic!("{other:?}"),
        }
        .to_owned(),
        other => panic!("not generated here: {other:?}"),
    }
}

/// The crate numbers groups by where they open. Ours are numbered by arena
/// order, so find which of our captures each group is.
fn group_order(pattern: &Pattern, node: NodeId, out: &mut Vec<usize>) {
    match &pattern.nodes[node.0].kind {
        NodeKind::Seq(c) | NodeKind::Choice(c) => {
            for &child in c {
                group_order(pattern, child, out);
            }
        }
        NodeKind::Repeat { child, .. } => group_order(pattern, *child, out),
        NodeKind::Capture { child, .. } => {
            let number = pattern.nodes[..node.0]
                .iter()
                .filter(|n| matches!(n.kind, NodeKind::Capture { .. }))
                .count();
            out.push(number);
            group_order(pattern, *child, out);
        }
        _ => {}
    }
}

/// A match and its captures, in our capture order.
type Found = (usize, usize, Vec<Option<(usize, usize)>>);

fn theirs(source: &str, order: &[usize], extent: Extent, text: &str) -> Vec<Found> {
    let regex = regex::bytes::Regex::new(source).expect("rendered regex is valid");
    let limit = if extent == Extent::Search {
        usize::MAX
    } else {
        1
    };
    regex
        .captures_iter(text.as_bytes())
        .take(limit)
        .map(|found| {
            let whole = found.get(0).expect("group 0");
            let mut captures = vec![None; order.len()];
            for (group, &ours) in order.iter().enumerate() {
                captures[ours] = found.get(group + 1).map(|m| (m.start(), m.end()));
            }
            (whole.start(), whole.end(), captures)
        })
        .collect()
}

fn ours(checked: &CheckedPattern, text: &str) -> Vec<Found> {
    let all = if checked.allowed_operations().allows(Operation::FindAll) {
        checked.find_all(text).expect("within budget")
    } else {
        checked
            .find(text)
            .expect("within budget")
            .into_iter()
            .collect()
    };
    all.into_iter()
        .map(|m| {
            let captures = m
                .captures
                .into_iter()
                .map(|c| c.map(|r| (r.start, r.end)))
                .collect();
            (m.span.start, m.span.end, captures)
        })
        .collect()
}

#[derive(Default, Debug)]
struct Counts {
    patterns: u64,
    compared: u64,
    matches: u64,
    captured: u64,
    differing: u64,
}

/// `policy` is what SafeX is asked to do; the crate is always leftmost-first.
fn differential(policy: MatchPolicy, strict: bool) -> Counts {
    let mut counts = Counts::default();
    let mut index = 0_u64;
    while counts.patterns < CASES {
        index += 1;
        let mut c = Seeded(SplitMix64::new(
            SEED.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        ));
        // ASCII, so that the crate's byte matching and ours agree on where a
        // character is.
        let mut config = Config {
            features: feature::ALL & !(feature::SCAN | feature::CONTEXT | feature::UNICODE),
            ..Config::default()
        };
        if c.below(2) == 0 {
            config = config.swarm(&mut c);
        }
        let extent = match smith::extent(&mut c) {
            Extent::EachLine(_) => Extent::Search,
            other => other,
        };
        let tree = smith::tree(&mut c, &config);
        let mut pattern = tree.pattern(extent);
        if policy == MatchPolicy::LeftmostFirst {
            pattern = first(pattern);
        }
        let Ok(checked) = CheckedPattern::compile(&pattern, Limits::default()) else {
            // Over a budget, or (for the control) ambiguous.
            continue;
        };
        let body = render(&pattern, pattern.root);
        let source = match extent {
            Extent::WholeText => format!(r"(?-u)\A(?:{body})\z"),
            Extent::AtStart => format!(r"(?-u)\A(?:{body})"),
            _ => format!("(?-u){body}"),
        };
        let mut order = Vec::new();
        group_order(&pattern, pattern.root, &mut order);
        counts.patterns += 1;
        for _ in 0..4 {
            let text = smith::text(&mut c, &config, 10);
            let expected = theirs(&source, &order, extent, &text);
            let got = ours(&checked, &text);
            counts.compared += 1;
            counts.matches += got.len() as u64;
            counts.captured += got.iter().flat_map(|m| m.2.iter().flatten()).count() as u64;
            if got != expected {
                assert!(
                    !strict,
                    "seed {SEED:#x} case {index} {text:?} /{source}/: {got:?} != {expected:?}"
                );
                counts.differing += 1;
            }
        }
    }
    counts
}

#[test]
fn leftmost_first_agrees_with_the_regex_crate() {
    let counts = differential(MatchPolicy::LeftmostFirst, true);
    println!("leftmost-first vs regex, seed {SEED:#x}: {counts:?}");
    assert!(counts.patterns >= 20_000, "{counts:?}");
    assert!(counts.matches > 20_000, "{counts:?}");
    assert!(counts.captured > 5_000, "{counts:?}");
}

/// The control: leftmost-longest is a different rule and must show up.
#[test]
fn negative_control_leftmost_longest_differs_from_the_regex_crate() {
    let counts = differential(MatchPolicy::LeftmostLongest, false);
    println!("leftmost-first control: {counts:?}");
    assert!(counts.differing > 500, "{counts:?}");
}

#[test]
fn the_first_branch_wins_and_priority_is_what_tokens_files_mean() {
    // A keyword listed before an identifier keeps its priority.
    let mut ir = Ir::new();
    let keyword = ir.literal("if");
    let letter = ir.set(&[('a', 'z')]);
    let name = ir.repeat(letter, 1, None);
    let token = ir.choice(&[keyword, name]);
    let p = first(ir.finish(token, Extent::Search));
    let checked = CheckedPattern::compile(&p, Limits::default()).unwrap();
    assert_eq!(
        checked.ambiguity_analysis(),
        &AmbiguityAnalysis::NotApplicable
    );
    let found: Vec<(usize, usize)> = ours(&checked, "iffy if x")
        .iter()
        .map(|m| (m.0, m.1))
        .collect();
    assert_eq!(found, [(0, 2), (2, 4), (5, 7), (8, 9)]);
}

#[test]
fn it_is_an_explicit_choice() {
    let mut ir = Ir::new();
    let a = ir.literal("a");
    let mut p = ir.finish(a, Extent::Search);
    assert_eq!(p.policies.match_policy, MatchPolicy::LeftmostLongest);
    p.policies.match_policy = MatchPolicy::LeftmostFirst;
    let e = CheckedPattern::compile(&p, Limits::default()).unwrap_err();
    assert_eq!(e.id.as_str(), "SFX-IR-007");
    let mut ir = Ir::new();
    let a = ir.literal("a");
    let lazy = ir.add(NodeKind::Repeat {
        child: a,
        min: 0,
        max: None,
        lazy: true,
    });
    let p = first(ir.finish(lazy, Extent::EachLine(LineFamily::Safex)));
    let e = CheckedPattern::compile(&p, Limits::default()).unwrap_err();
    assert_eq!(e.id.as_str(), "SFX-M1-001");
}
