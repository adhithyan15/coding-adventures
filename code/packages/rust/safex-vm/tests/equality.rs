//! # `the same text as` (SAFEX20 §7.3)
//!
//! Equality is the one primitive that is not a regular construction, so it is
//! held to three things here:
//!
//! - its **meaning**, against the exhaustive matcher (which compares the
//!   captured characters literally) on 20,000 accepted patterns;
//! - the **checker's promise**, against brute force: no accepted pattern gives
//!   any short text two results;
//! - every **restriction**, by its diagnostic.
//!
//! The differential against PCRE2's backreferences is `#[ignore]`d: it needs
//! the `pcre2test` program on the machine. Run it with
//! `cargo test -p safex-vm --test equality -- --ignored`.

mod support;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use safex_vm::ir::{AmbiguityPolicy, LineFamily, MatchPolicy, NodeId};
use safex_vm::{
    modelled_step_bound, CheckedPattern, CompileError, Extent, Ir, Limits, MatchError, NodeKind,
    Operation, Pattern,
};
use support::oracle::{all_matches, conflict, Policy};
use support::smith::{Choices, Tree};

const SEED: u64 = 0x5AFE_2100_0011;
/// Accepted patterns the two generated suites must each get through.
const CASES: u64 = 20_000;

struct Seeded(SplitMix64);

impl Choices for Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0.bounded(n)
    }
}

fn seeded(stream: u64, index: u64) -> Seeded {
    Seeded(SplitMix64::new(
        SEED.wrapping_add(stream << 48)
            .wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
    ))
}

fn pattern(extent: Extent, f: impl FnOnce(&mut Ir) -> NodeId) -> Pattern {
    let mut ir = Ir::new();
    let root = f(&mut ir);
    ir.finish(root, extent)
}

fn compile(p: &Pattern) -> CheckedPattern {
    CheckedPattern::compile(p, Limits::default()).unwrap_or_else(|e| panic!("{e}: {p:?}"))
}

fn refused(p: &Pattern) -> CompileError {
    CheckedPattern::compile(p, Limits::default()).expect_err("must be refused")
}

fn id(p: &Pattern) -> &'static str {
    refused(p).id.as_str()
}

fn span(p: &CheckedPattern, text: &str) -> Option<(usize, usize)> {
    let found = p.find(text).expect("within budget");
    found.map(|m| (m.span.start, m.span.end))
}

fn letters(ir: &mut Ir, min: u32, max: u32) -> NodeId {
    let letter = ir.set(&[('a', 'z')]);
    ir.repeat(letter, min, Some(max))
}

/// `<name>…</name>`: `<`, x: 1 to 8 letters, `>`, `-`*, `</`, same x, `>`.
fn tag(extent: Extent) -> Pattern {
    pattern(extent, |ir| {
        let open = ir.literal("<");
        let name = letters(ir, 1, 8);
        let name = ir.capture("x", name);
        let gt = ir.literal(">");
        let dash = ir.literal("-");
        let body = ir.repeat(dash, 0, None);
        let close = ir.literal("</");
        let same = ir.same_text("x");
        let end = ir.literal(">");
        ir.seq(&[open, name, gt, body, close, same, end])
    })
}

// --- Behaviour ---------------------------------------------------------------

#[test]
fn it_matches_the_captured_text_and_no_other() {
    let p = compile(&tag(Extent::WholeText));
    for (text, yes) in [
        ("<b></b>", true),
        ("<tag>--</tag>", true),
        ("<tag></tab>", false),
        ("<tag></ta>", false),
        ("<ta></tag>", false),
        ("<></>", false),
    ] {
        assert_eq!(p.is_match(text), Ok(yes), "{text}");
    }
    let found = p.find("<ab>-</ab>").unwrap().unwrap();
    assert_eq!(found.captures, [Some(1..3)]);
}

#[test]
fn each_line_compares_within_one_line() {
    let p = compile(&tag(Extent::EachLine(LineFamily::Safex)));
    assert_eq!(span(&p, "<a></b>\r\n<cd></cd>\n"), Some((9, 18)));
    assert_eq!(p.is_match("<a></\na>"), Ok(false));
}

#[test]
fn only_the_single_start_operations_are_allowed() {
    for extent in [
        Extent::WholeText,
        Extent::AtStart,
        Extent::EachLine(LineFamily::Safex),
    ] {
        let p = compile(&tag(extent));
        let allowed = p.allowed_operations();
        assert!(allowed.allows(Operation::Matches) && allowed.allows(Operation::Find));
        for operation in [Operation::FindAll, Operation::Split, Operation::Replace] {
            assert!(!allowed.allows(operation), "{extent:?} {operation:?}");
        }
        assert!(matches!(
            p.find_all("<a></a>"),
            Err(MatchError::OperationNotAllowed { .. })
        ));
        assert!(p.split("<a></a>").is_err() && p.replace("<a></a>", &[]).is_err());
    }
}

/// `any* (x: "aa") same-x` at the start: captures at different places are
/// being compared at once, each a different distance in. The longest end must
/// still be found.
#[test]
fn several_comparisons_run_side_by_side() {
    let p = compile(&pattern(Extent::AtStart, |ir| {
        let a = ir.set(&[('a', 'a')]);
        let any = ir.repeat(a, 0, None);
        let two = ir.literal("aa");
        let two = ir.capture("x", two);
        let same = ir.same_text("x");
        ir.seq(&[any, two, same])
    }));
    assert_eq!(span(&p, "aaaaa"), Some((0, 5)));
    assert_eq!(span(&p, "aaaaaaaaa"), Some((0, 9)));
    assert_eq!(span(&p, "aaa"), None);
}

#[test]
fn an_empty_capture_equals_the_empty_text_at_once_even_in_a_loop() {
    let p = compile(&pattern(Extent::WholeText, |ir| {
        let a = ir.literal("a");
        let maybe = ir.repeat(a, 0, Some(1));
        let x = ir.capture("x", maybe);
        let dot = ir.literal(".");
        let same = ir.same_text("x");
        let end = ir.literal("!");
        ir.seq(&[x, dot, same, end])
    }));
    for (text, yes) in [(".!", true), ("a.a!", true), ("a.!", false), (".a!", false)] {
        assert_eq!(p.is_match(text), Ok(yes), "{text}");
    }
}

#[test]
fn a_reference_may_be_repeated_and_copied_again() {
    // (x: letters) "=" (same x ",")* ; then (y: same x) "." same y
    let p = compile(&pattern(Extent::WholeText, |ir| {
        let x = letters(ir, 1, 3);
        let x = ir.capture("x", x);
        let eq = ir.literal("=");
        let same = ir.same_text("x");
        let comma = ir.literal(",");
        let item = ir.seq(&[same, comma]);
        let items = ir.repeat(item, 0, None);
        let semi = ir.literal(";");
        let again = ir.same_text("x");
        let y = ir.capture("y", again);
        let dot = ir.literal(".");
        let last = ir.same_text("y");
        ir.seq(&[x, eq, items, semi, y, dot, last])
    }));
    assert_eq!(p.is_match("ab=;ab.ab"), Ok(true));
    assert_eq!(p.is_match("ab=ab,ab,ab,;ab.ab"), Ok(true));
    assert_eq!(p.is_match("ab=ab,a,;ab.ab"), Ok(false));
    assert_eq!(p.is_match("ab=;ab.ac"), Ok(false));
}

/// Found by the `differential` fuzz target: a comparison that is never written
/// out left the program marked as comparing, and validation failed with an
/// internal error.
#[test]
fn a_comparison_repeated_no_times_is_not_an_internal_error() {
    let p = compile(&pattern(Extent::WholeText, |ir| {
        let a = ir.literal("a");
        let x = ir.capture("x", a);
        let same = ir.same_text("x");
        let never = ir.repeat(same, 0, Some(0));
        ir.seq(&[x, never])
    }));
    assert_eq!(p.is_match("a"), Ok(true));
    assert_eq!(p.is_match("aa"), Ok(false));
    // The pattern still says `the same text as`.
    assert!(!p.allowed_operations().allows(Operation::FindAll));
}

// --- Restrictions --------------------------------------------------------------

fn x_then(extent: Extent, f: impl FnOnce(&mut Ir) -> NodeId) -> Pattern {
    pattern(extent, |ir| {
        let x = letters(ir, 1, 3);
        let x = ir.capture("x", x);
        let dot = ir.literal(".");
        let rest = f(ir);
        ir.seq(&[x, dot, rest])
    })
}

#[test]
fn a_search_is_refused() {
    let p = x_then(Extent::Search, |ir| ir.same_text("x"));
    assert_eq!(id(&p), "SFX-PRIM-003");
}

#[test]
fn leftmost_first_is_refused() {
    let mut p = x_then(Extent::WholeText, |ir| ir.same_text("x"));
    p.policies.match_policy = MatchPolicy::LeftmostFirst;
    p.policies.ambiguity = AmbiguityPolicy::Report;
    assert_eq!(id(&p), "SFX-IR-007");
}

#[test]
fn the_capture_must_be_earlier() {
    let undefined = x_then(Extent::WholeText, |ir| ir.same_text("y"));
    assert_eq!(id(&undefined), "SFX-IR-005");
    let later = pattern(Extent::WholeText, |ir| {
        let same = ir.same_text("x");
        let x = ir.literal("a");
        let x = ir.capture("x", x);
        ir.seq(&[same, x])
    });
    assert_eq!(id(&later), "SFX-IR-005");
    // Defined earlier in the arena, but read first.
    let after = pattern(Extent::WholeText, |ir| {
        let x = ir.literal("a");
        let x = ir.capture("x", x);
        let same = ir.same_text("x");
        ir.seq(&[same, x])
    });
    assert_eq!(id(&after), "SFX-IR-005");
    let inside_itself = pattern(Extent::WholeText, |ir| {
        let same = ir.same_text("x");
        ir.capture("x", same)
    });
    assert_eq!(id(&inside_itself), "SFX-IR-005");
    let other_branch = pattern(Extent::WholeText, |ir| {
        let x = ir.literal("a");
        let x = ir.capture("x", x);
        let same = ir.same_text("x");
        ir.choice(&[x, same])
    });
    assert_eq!(id(&other_branch), "SFX-IR-005");
}

#[test]
fn the_capture_must_be_on_every_path() {
    let optional = |max| {
        pattern(Extent::WholeText, |ir| {
            let x = ir.literal("a");
            let x = ir.capture("x", x);
            let maybe = ir.repeat(x, 0, Some(max));
            let same = ir.same_text("x");
            ir.seq(&[maybe, same])
        })
    };
    assert_eq!(id(&optional(1)), "SFX-PRIM-008");
    assert_eq!(id(&optional(0)), "SFX-PRIM-008");
    let one_branch = pattern(Extent::WholeText, |ir| {
        let x = ir.literal("a");
        let x = ir.capture("x", x);
        let z = ir.literal("z");
        let either = ir.choice(&[x, z]);
        let same = ir.same_text("x");
        ir.seq(&[either, same])
    });
    assert_eq!(id(&one_branch), "SFX-PRIM-008");
    let repeated = pattern(Extent::WholeText, |ir| {
        let x = ir.literal("a");
        let x = ir.capture("x", x);
        let twice = ir.repeat(x, 2, Some(2));
        let same = ir.same_text("x");
        ir.seq(&[twice, same])
    });
    assert_eq!(id(&repeated), "SFX-IR-004");
    // On every path: a single branch, exactly once, and in the same branch.
    let fine = pattern(Extent::WholeText, |ir| {
        let x = ir.literal("a");
        let x = ir.capture("x", x);
        let once = ir.repeat(x, 1, Some(1));
        let only = ir.choice(&[once]);
        let same = ir.same_text("x");
        let both = ir.seq(&[only, same]);
        let z = ir.literal("z");
        ir.choice(&[both, z])
    });
    assert_eq!(compile(&fine).is_match("aa"), Ok(true));
}

#[test]
fn a_reference_cannot_sit_in_a_window() {
    let p = x_then(Extent::WholeText, |ir| {
        let same = ir.same_text("x");
        ir.context(false, false, same)
    });
    assert_eq!(id(&p), "SFX-IR-003");
}

#[test]
fn the_capture_needs_a_bound_within_the_limit() {
    let of = |x: fn(&mut Ir) -> NodeId| {
        pattern(Extent::WholeText, move |ir| {
            let x = x(ir);
            let x = ir.capture("x", x);
            let dot = ir.literal(".");
            let same = ir.same_text("x");
            ir.seq(&[x, dot, same])
        })
    };
    let unbounded = of(|ir| {
        let a = ir.literal("a");
        ir.repeat(a, 0, None)
    });
    assert_eq!(id(&unbounded), "SFX-PRIM-005");
    let scanned = of(|ir| ir.scan_up_to(&["."], false));
    assert_eq!(id(&scanned), "SFX-PRIM-005");
    let nested = of(|ir| {
        let a = ir.set(&[('a', 'a')]);
        ir.nested('(', ')', 1, a)
    });
    assert_eq!(id(&nested), "SFX-PRIM-005");
    // Exactly at the limit, and one past it.
    let limits = Limits {
        max_same_text_length: 3,
        ..Limits::default()
    };
    let at = of(|ir| letters(ir, 1, 3));
    let past = of(|ir| letters(ir, 1, 4));
    CheckedPattern::compile(&at, limits).unwrap();
    let e = CheckedPattern::compile(&past, limits).unwrap_err();
    assert_eq!(e.id.as_str(), "SFX-PRIM-005");
}

/// `a* a*` gives one result, so the pattern is fine for the result check, but
/// before a referenced capture it has to have one derivation.
#[test]
fn a_harmless_split_before_the_capture_is_an_error() {
    let split = |referenced: bool| {
        pattern(Extent::WholeText, |ir| {
            let a = ir.literal("a");
            let one = ir.repeat(a, 0, None);
            let a = ir.literal("a");
            let two = ir.repeat(a, 0, None);
            let x = ir.literal("b");
            let x = ir.capture("x", x);
            let mut steps = vec![one, two, x];
            if referenced {
                steps.push(ir.same_text("x"));
            }
            ir.seq(&steps)
        })
    };
    CheckedPattern::compile(&split(false), Limits::default()).unwrap();
    assert_eq!(id(&split(true)), "SFX-PRIM-006");
}

/// The copy may read more than the comparison would (`a|b` against itself),
/// so two results of the copy are "not decided": refused, never accepted,
/// whatever the ambiguity policy says.
#[test]
fn two_results_of_the_copy_are_not_analysed_and_refused() {
    let ambiguous = |policy| {
        let mut p = pattern(Extent::WholeText, |ir| {
            let x = ir.literal("a");
            let x = ir.capture("x", x);
            let same = ir.same_text("x");
            let a = ir.literal("a");
            let y = ir.repeat(a, 0, Some(1));
            let y = ir.capture("y", y);
            let a = ir.literal("a");
            let z = ir.repeat(a, 0, Some(1));
            let z = ir.capture("z", z);
            ir.seq(&[x, same, y, z])
        });
        p.policies.ambiguity = policy;
        p
    };
    assert_eq!(id(&ambiguous(AmbiguityPolicy::Reject)), "SFX-LIM-007");
}

/// A position inside the capture is a test where it was captured, not where it
/// is compared, so the copy must not carry it.
#[test]
fn positions_inside_the_capture_do_not_restrict_the_comparison() {
    use safex_vm::ir::PositionKind;
    let p = compile(&pattern(Extent::WholeText, |ir| {
        let start = ir.position(PositionKind::StartOfText);
        let a = ir.literal("a");
        let x = ir.seq(&[start, a]);
        let x = ir.capture("x", x);
        let same = ir.same_text("x");
        ir.seq(&[x, same])
    }));
    assert_eq!(p.is_match("aa"), Ok(true));
}

#[test]
fn a_checker_out_of_budget_refuses() {
    let limits = Limits {
        max_ambiguity_check_steps: 5,
        ..Limits::default()
    };
    let e = CheckedPattern::compile(&tag(Extent::WholeText), limits).unwrap_err();
    assert_eq!(e.id.as_str(), "SFX-LIM-007");
}

/// Copies of copies double each time: priced before anything is written.
#[test]
fn copies_of_copies_are_priced_before_they_are_written() {
    let p = pattern(Extent::WholeText, |ir| {
        let a = ir.literal("a");
        let mut steps = vec![ir.capture("c0", a)];
        for i in 1..40 {
            let dot = ir.literal(".");
            let one = ir.same_text(&format!("c{}", i - 1));
            let two = ir.same_text(&format!("c{}", i - 1));
            let both = ir.seq(&[one, two]);
            steps.push(dot);
            steps.push(ir.capture(&format!("c{i}"), both));
        }
        ir.seq(&steps)
    });
    let limits = Limits {
        max_same_text_length: u32::MAX,
        ..Limits::default()
    };
    let e = CheckedPattern::compile(&p, limits).unwrap_err();
    assert!(e.id.as_str().starts_with("SFX-LIM-"), "{e}");
}

// --- Generated patterns --------------------------------------------------------

/// Shapes around one or two comparisons. What is captured, what lies between
/// and what follows are drawn from small pools over `a`, `b` and `=`, so that
/// many are accepted and many match.
fn generate(c: &mut dyn Choices) -> Tree {
    fn lit(s: &str) -> Tree {
        Tree::Literal(s.into())
    }
    fn set(c: &mut dyn Choices) -> Tree {
        Tree::Set(match c.below(3) {
            0 => vec![(u32::from('a'), u32::from('a'))],
            1 => vec![(u32::from('a'), u32::from('b'))],
            _ => vec![(u32::from('='), u32::from('='))],
        })
    }
    fn small(c: &mut dyn Choices, depth: u32) -> Tree {
        use safex_vm::ir::PositionKind;
        match c.below(if depth == 0 { 6 } else { 10 }) {
            0 => lit("a"),
            1 => lit("b"),
            2 => lit("="),
            3 => set(c),
            4 => lit("ab"),
            5 => Tree::Seq(Vec::new()),
            6 => {
                let min = c.below(2) as u32;
                let max = min + c.below(3) as u32;
                Tree::Repeat(Box::new(small(c, depth - 1)), min, Some(max))
            }
            7 => Tree::Choice(vec![small(c, depth - 1), small(c, depth - 1)]),
            8 => Tree::Seq(vec![small(c, depth - 1), small(c, depth - 1)]),
            _ => Tree::Position(if c.below(2) == 0 {
                PositionKind::StartOfText
            } else {
                PositionKind::WordBoundary
            }),
        }
    }
    fn capture(c: &mut dyn Choices, name: &str) -> Tree {
        Tree::Capture(name.into(), Box::new(small(c, 2)))
    }
    fn between(c: &mut dyn Choices) -> Tree {
        match c.below(6) {
            0 => Tree::Seq(Vec::new()),
            1 | 2 => lit("="),
            3 => Tree::Repeat(Box::new(lit("=")), 0, None),
            4 => Tree::Repeat(Box::new(set(c)), 0, None),
            _ => small(c, 1),
        }
    }
    fn reference(c: &mut dyn Choices) -> Tree {
        let same = Tree::Same(c.below(2) as u32);
        match c.below(6) {
            0 => Tree::Repeat(Box::new(same), 0, Some(2)),
            1 => Tree::Repeat(Box::new(Tree::Seq(vec![same, lit("=")])), 0, None),
            2 => Tree::Choice(vec![same, lit("=")]),
            _ => same,
        }
    }
    let lead = match c.below(4) {
        0 => between(c),
        _ => Tree::Seq(Vec::new()),
    };
    let mut steps = vec![lead, capture(c, "x"), between(c)];
    if c.below(4) == 0 {
        steps.push(capture(c, "y"));
    }
    steps.push(reference(c));
    if c.below(3) == 0 {
        steps.push(between(c));
        steps.push(reference(c));
    }
    if c.below(3) == 0 {
        steps.push(small(c, 1));
    }
    let tree = Tree::Seq(steps);
    // Sometimes the whole comparison is one branch of a choice.
    match c.below(8) {
        0 => Tree::Choice(vec![tree, lit("b=")]),
        _ => tree,
    }
}

fn extent(c: &mut dyn Choices) -> Extent {
    match c.below(4) {
        0 => Extent::AtStart,
        1 => Extent::EachLine(LineFamily::Safex),
        _ => Extent::WholeText,
    }
}

/// Texts that repeat themselves, as equality wants: pieces, chosen from a few
/// and some of them again.
fn text(c: &mut dyn Choices) -> String {
    let piece = |c: &mut dyn Choices| -> &'static str {
        let pieces = if c.below(8) == 0 { 7 } else { 6 };
        ["a", "b", "=", "ab", "", "a=", "\n"][c.below(pieces) as usize]
    };
    let one = format!("{}{}", piece(c), piece(c));
    let other = piece(c);
    let mut out = String::new();
    for _ in 0..c.below(5) {
        match c.below(4) {
            0 => out.push_str(other),
            1 => out.push('='),
            _ => out.push_str(&one),
        }
    }
    out.truncate(12);
    out
}

/// A string the tree would likely match: walk it, and write what was
/// captured again wherever it is compared. Positions are ignored, so it may
/// not match after all.
fn sample(node: &Tree, c: &mut dyn Choices, passed: &mut Vec<String>) -> String {
    match node {
        Tree::Literal(s) => s.clone(),
        Tree::Set(ranges) => {
            let (low, high) = ranges[c.below(ranges.len() as u64) as usize];
            let pick = low + c.below(u64::from(high - low) + 1) as u32;
            char::from_u32(pick).into_iter().collect()
        }
        Tree::Seq(children) => children.iter().map(|t| sample(t, c, passed)).collect(),
        Tree::Choice(children) => {
            let branch = &children[c.below(children.len() as u64) as usize];
            sample(branch, c, &mut passed.clone())
        }
        Tree::Repeat(child, min, max) => {
            let most = max.unwrap_or(min + 2);
            let times = u64::from(*min) + c.below(u64::from(most - min) + 1);
            (0..times)
                .map(|_| sample(child, c, &mut passed.clone()))
                .collect()
        }
        Tree::Capture(_, child) => {
            let text = sample(child, c, passed);
            passed.push(text.clone());
            text
        }
        Tree::Same(pick) => match passed.len() {
            0 => String::new(),
            n => passed[*pick as usize % n].clone(),
        },
        _ => String::new(),
    }
}

/// Half sampled from the tree (a quarter of those then damaged), half noise.
fn input(tree: &Tree, c: &mut dyn Choices) -> String {
    if c.below(2) == 0 {
        return text(c);
    }
    let mut out: String = sample(tree, c, &mut Vec::new()).chars().take(12).collect();
    if c.below(4) == 0 {
        out.pop();
        out.push(['a', 'b', '='][c.below(3) as usize]);
    }
    out
}

/// Run `check` on generated patterns until `CASES` have been accepted.
fn accepted_cases(
    stream: u64,
    mut check: impl FnMut(&Tree, &Pattern, &CheckedPattern, &mut Seeded),
) -> (u64, u64) {
    let (mut accepted, mut refused) = (0, 0);
    for index in 0.. {
        let mut c = seeded(stream, index);
        let tree = generate(&mut c);
        let pattern = tree.pattern(extent(&mut c));
        match CheckedPattern::compile(&pattern, Limits::default()) {
            Ok(checked) => {
                check(&tree, &pattern, &checked, &mut c);
                accepted += 1;
            }
            Err(e) => {
                let id = e.id.as_str();
                assert!(
                    id.starts_with("SFX-AMBIG-") || ["SFX-LIM-007", "SFX-PRIM-006"].contains(&id),
                    "{e}: {pattern:?}"
                );
                refused += 1;
            }
        }
        if accepted == CASES {
            break;
        }
        assert!(index < 40 * CASES, "too few accepted: {accepted}");
    }
    (accepted, refused)
}

/// The comparison with the oracle: `None` if they agree.
fn disagrees(oracle_pattern: &Pattern, checked: &CheckedPattern, input: &str) -> Option<String> {
    let expected = all_matches(oracle_pattern, input, Policy::LeftmostLongest)
        .into_iter()
        .next();
    let got = checked.find(input).expect("within budget");
    assert_eq!(
        checked.is_match(input).expect("within budget"),
        got.is_some()
    );
    match (got, expected) {
        (None, None) => None,
        (Some(m), Some(w)) => {
            let captures: Vec<_> = m
                .captures
                .iter()
                .map(|c| c.as_ref().map(|r| (r.start, r.end)))
                .collect();
            let same =
                (m.span.start, m.span.end) == (w.start, w.end) && w.captures == [captures.clone()];
            (!same).then(|| format!("{m:?} != {w:?}"))
        }
        (got, expected) => Some(format!("{got:?} != {expected:?}")),
    }
}

#[test]
fn equality_agrees_with_the_oracle() {
    let (mut matched, mut inputs) = (0_u64, 0_u64);
    let (accepted, refused) = accepted_cases(1, |tree, pattern, checked, c| {
        for _ in 0..4 {
            let input = input(tree, c);
            if let Some(why) = disagrees(pattern, checked, &input) {
                panic!("{why} on {input:?}: {pattern:?}");
            }
            let (found, usage) = checked.find_with_usage(&input).unwrap();
            let chars = input.chars().count() as u64;
            let bound = modelled_step_bound(checked.weighted_size(), chars).unwrap();
            assert!(
                usage.steps <= bound,
                "{} > {bound}: {pattern:?} {input:?}",
                usage.steps
            );
            matched += u64::from(found.is_some_and(|m| !m.span.is_empty()));
            inputs += 1;
        }
    });
    println!("EQUAL | {accepted} accepted | {refused} refused | {inputs} inputs | {matched} non-empty matches");
    assert!(matched > inputs / 20, "{matched} of {inputs}");
}

/// The control: judge the VM by a pattern in which each comparison is replaced
/// by "the same shape again" rather than the same text. The suite above must
/// be able to see that difference.
#[test]
fn negative_control_shape_is_not_text() {
    // Replace every reference by a fresh copy of the captured set.
    fn shape(pattern: &Pattern) -> Pattern {
        let mut twin = pattern.clone();
        for i in 0..twin.nodes.len() {
            let NodeKind::SameText { name } = &twin.nodes[i].kind else {
                continue;
            };
            let child = twin.nodes.iter().find_map(|n| match &n.kind {
                NodeKind::Capture { name: n, child, .. } if n == name => Some(*child),
                _ => None,
            });
            twin.nodes[i].kind = twin.nodes[child.expect("a capture").0].kind.clone();
        }
        twin
    }
    let mut caught = 0_u64;
    for index in 0..4_000 {
        let mut c = seeded(1, index);
        let tree = generate(&mut c);
        let pattern = tree.pattern(extent(&mut c));
        let Ok(checked) = CheckedPattern::compile(&pattern, Limits::default()) else {
            continue;
        };
        let twin = shape(&pattern);
        for _ in 0..4 {
            caught += u64::from(disagrees(&twin, &checked, &input(&tree, &mut c)).is_some());
        }
    }
    println!("EQUAL control | {caught} mismatches caught");
    assert!(caught > 20, "{caught}");
}

/// Every string over `alphabet` of at most `longest` characters.
fn strings(alphabet: &[char], longest: usize) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut last = 0;
    for _ in 0..longest {
        let end = all.len();
        for i in last..end {
            for &c in alphabet {
                let mut s = all[i].clone();
                s.push(c);
                all.push(s);
            }
        }
        last = end;
    }
    all
}

/// The promise of the checker, both sides held to brute force: an accepted
/// pattern gives no text two results. The refusals are the control: some of
/// the refused patterns really do have two, so a checker that accepted
/// everything would be caught by this very loop.
#[test]
fn no_accepted_pattern_has_two_results() {
    let inputs = strings(&['a', 'b', '='], 5);
    let (mut accepted, mut refused, mut really) = (0_u64, 0_u64, 0_u64);
    for index in 0.. {
        let mut c = seeded(2, index);
        let tree = generate(&mut c);
        let pattern = tree.pattern(extent(&mut c));
        let found = || inputs.iter().find(|t| conflict(&pattern, t));
        match CheckedPattern::compile(&pattern, Limits::default()) {
            Ok(_) => {
                accepted += 1;
                if let Some(input) = found() {
                    panic!("accepted, yet ambiguous on {input:?}: {pattern:?}");
                }
            }
            Err(_) => {
                refused += 1;
                if refused <= 2_000 && found().is_some() {
                    really += 1;
                }
            }
        }
        if accepted == CASES {
            break;
        }
    }
    println!(
        "EQUAL checker | {accepted} accepted | {refused} refused | {really} of the first 2000 refusals \
         have two results on {} strings",
        inputs.len()
    );
    assert!(really > 200, "{really}");
}

// --- Against PCRE2 ---------------------------------------------------------------

/// The tree as a PCRE2 pattern. Backtracking explores every reading, so for a
/// whole text the yes/no answer does not depend on PCRE2's preference, and an
/// accepted pattern has one set of captures.
fn pcre(node: &Tree, passed: &mut Vec<String>) -> String {
    use safex_vm::ir::PositionKind;
    match node {
        Tree::Literal(s) => format!("(?:{s})"),
        Tree::Set(ranges) => {
            let inner: String = ranges
                .iter()
                .map(|&(a, b)| format!("\\x{{{a:x}}}-\\x{{{b:x}}}"))
                .collect();
            format!("[{inner}]")
        }
        Tree::Seq(c) => format!(
            "(?:{})",
            c.iter().map(|t| pcre(t, passed)).collect::<String>()
        ),
        Tree::Choice(c) => {
            let branches: Vec<String> = c.iter().map(|t| pcre(t, &mut passed.clone())).collect();
            format!("(?:{})", branches.join("|"))
        }
        Tree::Repeat(child, min, max) => {
            let inner = pcre(child, &mut passed.clone());
            let max = max.map(|m| m.to_string()).unwrap_or_default();
            format!("(?:{inner}){{{min},{max}}}")
        }
        Tree::Capture(name, child) => {
            let inner = pcre(child, passed);
            passed.push(name.clone());
            format!("(?<{name}>{inner})")
        }
        Tree::Position(PositionKind::StartOfText) => "\\A".into(),
        Tree::Position(PositionKind::WordBoundary) => "\\b".into(),
        Tree::Same(pick) => match passed.len() {
            0 => "(?:)".into(),
            n => format!("\\k<{}>", passed[*pick as usize % n]),
        },
        other => panic!("not generated: {other:?}"),
    }
}

/// Run `pcre2test` over `script` and return its output.
fn pcre2test(script: String) -> String {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("pcre2test")
        .args(["-q", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("pcre2test must be on PATH for this test");
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(script.as_bytes()));
    let out = child.wait_with_output().expect("pcre2test runs");
    writer.join().unwrap().expect("script written");
    assert!(out.status.success(), "{:?}", out.status);
    String::from_utf8(out.stdout).expect("UTF-8 output")
}

#[test]
#[ignore = "needs pcre2test on PATH"]
fn equality_agrees_with_pcre2() {
    let mut script = String::new();
    let mut expected: Vec<(bool, String)> = Vec::new();
    let mut patterns = 0;
    for index in 0.. {
        let mut c = seeded(3, index);
        let tree = generate(&mut c);
        let pattern = tree.pattern(Extent::WholeText);
        let Ok(checked) = CheckedPattern::compile(&pattern, Limits::default()) else {
            continue;
        };
        let regex = pcre(&tree, &mut Vec::new());
        assert!(!regex.contains('/'));
        script.push_str(&format!("/\\A{regex}\\z/utf\n"));
        for _ in 0..6 {
            let input = input(&tree, &mut c);
            let answer = checked.is_match(&input).unwrap();
            // Every character as an escape, so that nothing is trimmed.
            let subject: String = input
                .chars()
                .map(|ch| format!("\\x{{{:x}}}", u32::from(ch)))
                .collect();
            // A modifier that changes nothing writes the empty subject.
            let subject = if subject.is_empty() {
                "\\=offset=0".into()
            } else {
                subject
            };
            script.push_str(&format!("    {subject}\n"));
            expected.push((answer, format!("{regex} on {input:?}")));
        }
        script.push('\n');
        patterns += 1;
        if patterns == 20_000 {
            break;
        }
    }
    let output = pcre2test(script);
    // One "No match" or one group 0 line for each subject, in order.
    let answers: Vec<bool> = output
        .lines()
        .filter_map(|line| match line {
            "No match" => Some(false),
            _ => line.starts_with(" 0:").then_some(true),
        })
        .collect();
    assert_eq!(
        answers.len(),
        expected.len(),
        "pcre2test answered every subject"
    );
    let yes = answers.iter().filter(|&&a| a).count();
    for (pcre, (ours, what)) in answers.iter().zip(&expected) {
        assert_eq!(ours, pcre, "{what}");
    }
    println!(
        "PCRE2 | {patterns} patterns | {} subjects | {yes} matches | 0 disagreements",
        answers.len()
    );
    assert!(yes > answers.len() / 20);
}
