//! # `nested OPEN and CLOSE, at most D deep, containing X`
//!
//! Held to its meaning twice: to the exhaustive matcher, which reads a group
//! off the text with a depth counter, and to the `regex` crate, given the
//! same nesting written out to the bound.

mod support;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use safex_vm::ir::{LineFamily, NodeId};
use safex_vm::{
    modelled_step_bound, CheckedPattern, Extent, Ir, Limits, NodeKind, Operation, Pattern,
};
use support::oracle::{all_matches, Policy};
use support::smith::{Choices, Tree};

const SEED: u64 = 0x5AFE_2100_0012;
const CASES: u64 = 20_000;

struct Seeded(SplitMix64);

impl Choices for Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0.bounded(n)
    }
}

fn seeded(index: u64) -> Seeded {
    Seeded(SplitMix64::new(
        SEED.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
    ))
}

fn pattern(extent: Extent, f: impl FnOnce(&mut Ir) -> NodeId) -> Pattern {
    let mut ir = Ir::new();
    let root = f(&mut ir);
    ir.finish(root, extent)
}

fn anything(ir: &mut Ir) -> NodeId {
    ir.add(NodeKind::Set {
        ranges: vec![(0, 0xD7FF), (0xE000, 0x10_FFFF)],
    })
}

fn parens(extent: Extent, depth: u32) -> Pattern {
    pattern(extent, |ir| {
        let content = anything(ir);
        ir.nested('(', ')', depth, content)
    })
}

fn id(p: &Pattern, limits: Limits) -> &'static str {
    CheckedPattern::compile(p, limits)
        .expect_err("must be refused")
        .id
        .as_str()
}

#[test]
fn it_balances_to_the_depth_and_no_further() {
    let p = CheckedPattern::compile(&parens(Extent::WholeText, 2), Limits::default()).unwrap();
    for (text, yes) in [
        ("()", true),
        ("(a(b)c()d)", true),
        ("(é(\n))", true),
        ("((()))", false),
        ("(()", false),
        ("())", false),
        ("", false),
        ("a()", false),
    ] {
        assert_eq!(p.is_match(text), Ok(yes), "{text:?}");
    }
    let p = CheckedPattern::compile(&parens(Extent::Search, 1), Limits::default()).unwrap();
    let spans: Vec<_> = p
        .find_all("x((a)) (b")
        .unwrap()
        .into_iter()
        .map(|m| (m.span.start, m.span.end))
        .collect();
    assert_eq!(spans, [(2, 5)]);
}

/// The content set names both delimiters, and they are still delimiters:
/// otherwise the depth bound would mean nothing.
#[test]
fn a_delimiter_is_never_content() {
    let p = CheckedPattern::compile(&parens(Extent::WholeText, 1), Limits::default()).unwrap();
    assert_eq!(p.is_match("(())"), Ok(false));
    // A content set of only the delimiters leaves no content at all.
    let p = pattern(Extent::WholeText, |ir| {
        let content = ir.set(&[('(', ')')]);
        ir.nested('(', ')', 3, content)
    });
    let p = CheckedPattern::compile(&p, Limits::default()).unwrap();
    assert_eq!(p.is_match("((()))"), Ok(true));
    assert_eq!(p.is_match("(a)"), Ok(false));
    assert_eq!(p.is_match("(((())))"), Ok(false));
}

#[test]
fn every_restriction_has_its_refusal() {
    let limits = Limits::default();
    let with = |open: &str, close: &str, depth: u32, content: NodeKind| {
        pattern(Extent::Search, |ir| {
            let content = ir.add(content);
            ir.add(NodeKind::Nested {
                open: open.into(),
                close: close.into(),
                depth,
                content,
            })
        })
    };
    let a = || NodeKind::Set {
        ranges: vec![(97, 97)],
    };
    assert_eq!(id(&with("", ")", 1, a()), limits), "SFX-IR-001");
    assert_eq!(id(&with("(", "", 1, a()), limits), "SFX-IR-001");
    assert_eq!(id(&with("(", ")", 0, a()), limits), "SFX-IR-001");
    assert_eq!(id(&with("|", "|", 1, a()), limits), "SFX-PRIM-004");
    assert_eq!(id(&with("/*", "*/", 1, a()), limits), "SFX-M1-001");
    assert_eq!(
        id(&with("(", ")", 1, NodeKind::Seq(Vec::new())), limits),
        "SFX-M1-001"
    );
    let two = NodeKind::Literal {
        text: "ab".into(),
        case: safex_vm::ir::CaseMode::Exact,
    };
    assert_eq!(id(&with("(", ")", 1, two), limits), "SFX-M1-001");
    // The depth limit: at it, and one past it.
    let max = limits.max_nesting_depth_match;
    CheckedPattern::compile(&parens(Extent::WholeText, max), limits).unwrap();
    assert_eq!(
        id(&parens(Extent::WholeText, max + 1), limits),
        "SFX-LIM-003"
    );
    assert_eq!(
        id(&parens(Extent::WholeText, u32::MAX), limits),
        "SFX-LIM-003"
    );
    // Not inside a window.
    let windowed = pattern(Extent::Search, |ir| {
        let content = anything(ir);
        let group = ir.nested('(', ')', 1, content);
        ir.context(false, false, group)
    });
    assert_eq!(id(&windowed, limits), "SFX-IR-003");
}

/// The program grows linearly with the depth, and a group under a repetition
/// is expanded under the same instruction budget.
#[test]
fn the_program_is_linear_in_the_depth() {
    let limits = Limits {
        max_nesting_depth_match: 1_000,
        ..Limits::default()
    };
    let size = |depth| {
        CheckedPattern::compile(&parens(Extent::Search, depth), limits)
            .unwrap()
            .weighted_size()
    };
    let (ten, hundred, thousand) = (size(10), size(100), size(1_000));
    assert_eq!((thousand - hundred), 10 * (hundred - ten));
    let p = pattern(Extent::Search, |ir| {
        let content = anything(ir);
        let group = ir.nested('(', ')', 1_000, content);
        ir.repeat(group, 1_000, Some(1_000))
    });
    assert!(id(&p, limits).starts_with("SFX-LIM-"));
}

// --- Generated ------------------------------------------------------------------

fn content(c: &mut dyn Choices) -> Vec<(u32, u32)> {
    match c.below(4) {
        0 => vec![(0, 0xD7FF), (0xE000, 0x10_FFFF)],
        1 => vec![(u32::from('a'), u32::from('a'))],
        2 => vec![(u32::from('('), u32::from(')'))],
        _ => vec![(u32::from(')'), u32::from('b'))],
    }
}

fn generate(c: &mut dyn Choices) -> Tree {
    fn group(c: &mut dyn Choices) -> Tree {
        Tree::Nested(1 + c.below(4) as u32, content(c))
    }
    fn side(c: &mut dyn Choices) -> Tree {
        match c.below(7) {
            0 => Tree::Literal("a".into()),
            1 => Tree::Literal(")".into()),
            2 => Tree::Literal("(".into()),
            3 => Tree::Repeat(Box::new(Tree::Literal("a".into())), 0, None),
            4 => group(c),
            _ => Tree::Seq(Vec::new()),
        }
    }
    let middle = match c.below(6) {
        0 => Tree::Repeat(Box::new(group(c)), 0, None),
        1 => Tree::Choice(vec![group(c), Tree::Literal("b".into())]),
        2 => Tree::Capture("x".into(), Box::new(group(c))),
        3 => Tree::Seq(vec![group(c), group(c)]),
        _ => group(c),
    };
    let mut tree = Tree::Seq(vec![side(c), middle, side(c)]);
    tree.sanitize();
    tree
}

/// Half balanced text of some depth (sometimes one too deep for the pattern),
/// half noise.
fn text(c: &mut dyn Choices) -> String {
    let mut out = String::new();
    let mut open = 0;
    let balanced = c.below(2) == 0;
    let length = c.below(14);
    for _ in 0..length {
        match c.below(6) {
            0 | 1 => {
                out.push('(');
                open += 1;
            }
            2 | 3 if open > 0 || !balanced => {
                out.push(')');
                open -= 1;
            }
            4 => out.push(['b', '\n', 'é'][c.below(3) as usize]),
            _ => out.push('a'),
        }
    }
    if balanced {
        for _ in 0..open {
            out.push(')');
        }
    }
    out
}

fn extent(c: &mut dyn Choices) -> Extent {
    match c.below(5) {
        0 => Extent::WholeText,
        1 => Extent::AtStart,
        2 => Extent::EachLine(LineFamily::Safex),
        _ => Extent::Search,
    }
}

/// Every match by the VM and by the oracle; `None` if they agree.
fn disagrees(oracle_pattern: &Pattern, checked: &CheckedPattern, input: &str) -> Option<String> {
    let got = if checked.allowed_operations().allows(Operation::FindAll) {
        checked.find_all(input).expect("within budget")
    } else {
        checked
            .find(input)
            .expect("within budget")
            .into_iter()
            .collect()
    };
    let expected = all_matches(oracle_pattern, input, Policy::LeftmostLongest);
    let same = got.len() == expected.len()
        && got.iter().zip(&expected).all(|(m, w)| {
            let captures: Vec<_> = m
                .captures
                .iter()
                .map(|c| c.as_ref().map(|r| (r.start, r.end)))
                .collect();
            (m.span.start, m.span.end) == (w.start, w.end) && w.captures.contains(&captures)
        });
    (!same).then(|| format!("{got:?} != {expected:?}"))
}

/// Run `check` on generated patterns until `CASES` have been accepted.
fn accepted_cases(mut check: impl FnMut(&Pattern, &CheckedPattern, &mut Seeded)) -> (u64, u64) {
    let (mut accepted, mut refused) = (0, 0);
    for index in 0.. {
        let mut c = seeded(index);
        let tree = generate(&mut c);
        let pattern = tree.pattern(extent(&mut c));
        match CheckedPattern::compile(&pattern, Limits::default()) {
            Ok(checked) => {
                check(&pattern, &checked, &mut c);
                accepted += 1;
            }
            Err(e) => {
                assert!(e.id.as_str().starts_with("SFX-AMBIG-"), "{e}: {pattern:?}");
                refused += 1;
            }
        }
        if accepted == CASES {
            break;
        }
        assert!(index < 4 * CASES, "too few accepted: {accepted}");
    }
    (accepted, refused)
}

#[test]
fn nested_agrees_with_the_oracle() {
    let (mut matches, mut inputs) = (0_u64, 0_u64);
    let (accepted, refused) = accepted_cases(|pattern, checked, c| {
        for _ in 0..4 {
            let input = text(c);
            if let Some(why) = disagrees(pattern, checked, &input) {
                panic!("{why} on {input:?}: {pattern:?}");
            }
            let (found, usage) = checked.is_match_with_usage(&input).unwrap();
            let chars = input.chars().count() as u64;
            let bound = modelled_step_bound(checked.weighted_size(), chars).unwrap();
            assert!(usage.steps <= bound, "{pattern:?} {input:?}");
            matches += u64::from(found);
            inputs += 1;
        }
    });
    println!(
        "NESTED | {accepted} accepted | {refused} refused | {inputs} inputs | {matches} matched"
    );
    assert!(matches > inputs / 20, "{matches} of {inputs}");
}

/// The control: an oracle allowing one more level must be seen to differ.
#[test]
fn negative_control_one_level_too_deep_is_caught() {
    let mut caught = 0_u64;
    for index in 0..4_000 {
        let mut c = seeded(index);
        let tree = generate(&mut c);
        let pattern = tree.pattern(extent(&mut c));
        let Ok(checked) = CheckedPattern::compile(&pattern, Limits::default()) else {
            continue;
        };
        let mut deeper = pattern.clone();
        for node in &mut deeper.nodes {
            if let NodeKind::Nested { depth, .. } = &mut node.kind {
                *depth += 1;
            }
        }
        for _ in 0..4 {
            caught += u64::from(disagrees(&deeper, &checked, &text(&mut c)).is_some());
        }
    }
    println!("NESTED control | {caught} mismatches caught");
    assert!(caught > 100, "{caught}");
}

/// The same language as a regular expression: nesting written out `depth`
/// times. A group has one possible end, so leftmost-first and leftmost-longest
/// agree on it.
fn expanded(depth: u32) -> String {
    let mut inner = r"\([ab]*\)".to_owned();
    for _ in 1..depth {
        inner = format!(r"\((?:[ab]|{inner})*\)");
    }
    inner
}

#[test]
fn nested_agrees_with_the_regex_crate() {
    let mut inputs = 0_u64;
    for depth in 1..=5 {
        let p = pattern(Extent::Search, |ir| {
            let content = ir.set(&[('a', 'b')]);
            ir.nested('(', ')', depth, content)
        });
        let checked = CheckedPattern::compile(&p, Limits::default()).unwrap();
        let regex = regex::Regex::new(&expanded(depth)).unwrap();
        for index in 0..4_000 {
            let mut c = seeded((u64::from(depth) << 32) + index);
            let input: String = (0..c.below(20))
                .map(|_| ['(', '(', ')', ')', 'a', 'b', 'c'][c.below(7) as usize])
                .collect();
            let ours: Vec<_> = checked
                .find_all(&input)
                .unwrap()
                .into_iter()
                .map(|m| m.span)
                .collect();
            let theirs: Vec<_> = regex.find_iter(&input).map(|m| m.range()).collect();
            assert_eq!(ours, theirs, "depth {depth}: {input:?}");
            inputs += 1;
        }
    }
    println!("NESTED regex | 5 depths | {inputs} inputs");
}
