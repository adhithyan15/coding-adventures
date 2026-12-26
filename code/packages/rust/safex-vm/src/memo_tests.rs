//! # The memo of dead states changes no result
//!
//! Every case runs `find_all`, `split` and `replace` twice, remembering dead
//! states and not, and requires the same answers. The same comparison is then
//! pointed at deliberately broken memos, which it must catch.

use crate::ir::{AmbiguityPolicy, LineFamily, MatchPolicy, NodeKind};
use crate::memo::{Memo, Rule};
use crate::support::generate::Gen;
use crate::support::smith::{self, Choices, Config, Tree};
use crate::{CheckedPattern, Extent, Limits, Pattern, TemplatePart};
use coding_adventures_test_bootstrap::prng::SplitMix64;

const SEED: u64 = 0x5AFE_2100_0006;
/// Cases from each of the two smith shapes below.
const CASES: u64 = 12_000;

struct Seeded(SplitMix64);

impl Choices for Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0.bounded(n)
    }
}

/// Compile as SafeX does, or without captures under `ambiguity: report` if
/// the pattern is ambiguous. `None` if it is over a budget.
fn compile(mut pattern: Pattern) -> Option<CheckedPattern> {
    match CheckedPattern::compile(&pattern, Limits::default()) {
        Ok(checked) => Some(checked),
        Err(e) if e.id.as_str().starts_with("SFX-AMBIG-") => {
            for node in &mut pattern.nodes {
                if let NodeKind::Capture { child, .. } = node.kind {
                    node.kind = NodeKind::Seq(vec![child]);
                }
            }
            pattern.policies.ambiguity = AmbiguityPolicy::Report;
            CheckedPattern::compile(&pattern, Limits::default()).ok()
        }
        Err(e) => {
            assert!(e.id.as_str().starts_with("SFX-LIM-"), "{e}");
            None
        }
    }
}

/// An input long enough for searches to overlap, over the generator's
/// letters.
fn text(c: &mut dyn Choices) -> String {
    let config = Config::default();
    let mut out = String::new();
    for _ in 0..1 + c.below(8) {
        let piece = smith::text(c, &config, 8);
        // Repeated pieces make long runs of the same states.
        for _ in 0..1 + c.below(4) {
            out.push_str(&piece);
        }
    }
    out
}

/// Case `index`: a smith tree as it comes, or (on odd indices) inside the
/// shape that makes searches read past their matches: `a* b | c`.
fn case(index: u64) -> Option<(CheckedPattern, String)> {
    case_under(MatchPolicy::LeftmostLongest, index)
}

fn under(policy: MatchPolicy, mut pattern: Pattern) -> Pattern {
    if policy == MatchPolicy::LeftmostFirst {
        pattern.policies.match_policy = policy;
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
    }
    pattern
}

fn case_under(policy: MatchPolicy, index: u64) -> Option<(CheckedPattern, String)> {
    let mut c = Seeded(SplitMix64::new(
        SEED.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
    ));
    let mut config = Config::default();
    if c.below(4) != 0 {
        config = config.swarm(&mut c);
    }
    let mut tree = smith::tree(&mut c, &config);
    if index % 2 == 1 {
        config.depth = 2;
        let body = Tree::Repeat(Box::new(tree), 0, None);
        let stop = smith::tree(&mut c, &config);
        let short = smith::tree(&mut c, &config);
        tree = Tree::Choice(vec![Tree::Seq(vec![body, stop]), short]);
        tree.sanitize();
    }
    // Mostly the extent the memo is used in.
    let extent = match c.below(8) {
        0 => Extent::EachLine(LineFamily::Safex),
        _ => Extent::Search,
    };
    let checked = compile(under(policy, tree.pattern(extent)))?;
    let text = text(&mut c);
    Some((checked, text))
}

/// Everything the three iterating operations say.
fn results(checked: &CheckedPattern, rule: Rule, text: &str) -> String {
    let mut template = vec![TemplatePart::Literal("<".into())];
    for name in checked.capture_names() {
        template.push(TemplatePart::Capture(name.clone()));
        template.push(TemplatePart::Literal("|".into()));
    }
    // An error would make two different runs "differ" for the wrong reason.
    let (all, _) = checked.find_all_under(rule, text).expect("find_all");
    format!(
        "{all:?} {:?} {:?}",
        checked.split_under(rule, text).expect("split"),
        checked
            .replace_under(rule, text, &template)
            .expect("replace")
    )
}

/// Patterns that read far past their matches, with the texts that make them.
fn hostile() -> Vec<(CheckedPattern, String)> {
    hostile_under(MatchPolicy::LeftmostLongest)
}

fn hostile_under(policy: MatchPolicy) -> Vec<(CheckedPattern, String)> {
    let mut c = Seeded(SplitMix64::new(SEED ^ 0xFF));
    let letter = |l: char| Tree::Literal(l.to_string());
    let any = || Tree::Set(vec![(0, 0xD7FF), (0xE000, 0x10_FFFF)]);
    let star = |t: Tree| Tree::Repeat(Box::new(t), 0, None);
    let trees = [
        // .* b | a
        Tree::Choice(vec![Tree::Seq(vec![star(any()), letter('b')]), letter('a')]),
        // (aaa)* b | a | (end of text)
        Tree::Choice(vec![
            Tree::Seq(vec![star(Tree::Literal("aaa".into())), letter('b')]),
            letter('a'),
            Tree::Position(crate::ir::PositionKind::EndOfText),
        ]),
        // nothing, or .* b: an empty match everywhere
        Tree::Choice(vec![
            Tree::Seq(Vec::new()),
            Tree::Seq(vec![star(any()), letter('b')]),
        ]),
        // (x: a) .* (y: b) | (z: a)
        Tree::Choice(vec![
            Tree::Seq(vec![
                Tree::Capture("x".into(), Box::new(letter('a'))),
                star(any()),
                Tree::Capture("y".into(), Box::new(letter('b'))),
            ]),
            Tree::Capture("z".into(), Box::new(letter('a'))),
        ]),
        // a (.* end-of-line c)?
        Tree::Seq(vec![
            letter('a'),
            Tree::Repeat(
                Box::new(Tree::Seq(vec![
                    star(any()),
                    Tree::Position(crate::ir::PositionKind::EndOfLine(LineFamily::Safex)),
                    letter('c'),
                ])),
                0,
                Some(1),
            ),
        ]),
    ];
    let mut out = Vec::new();
    for tree in &trees {
        for _ in 0..60 {
            let mut input = String::new();
            for _ in 0..c.below(300) {
                input.push(match c.below(40) {
                    0 => 'b',
                    1 => '\r',
                    2 => '\n',
                    3 => 'c',
                    4 => '\u{10FFFF}',
                    _ => 'a',
                });
            }
            let pattern = under(policy, tree.pattern(Extent::Search));
            let checked = compile(pattern).expect("compiles");
            out.push((checked, input));
        }
    }
    out
}

#[test]
fn remembering_dead_states_changes_no_result() {
    let mut compared = 0;
    let mut remembered = 0;
    let cases = (0..2 * CASES).filter_map(case).chain(hostile());
    for (index, (checked, text)) in cases.enumerate() {
        compared += 1;
        assert_eq!(
            results(&checked, Rule::Sound, &text),
            results(&checked, Rule::Off, &text),
            "seed {SEED:#x} case {index}: {text:?}"
        );
        let usage = checked.find_all_under(Rule::Sound, &text).expect("runs").1;
        remembered += u64::from(usage.memo_bytes > 0);
    }
    println!("memo: {compared} cases compared, {remembered} recorded a dead state");
    assert!(compared >= 20_000, "{compared}");
    assert!(remembered > compared / 10, "{remembered}");
}

/// The generator of the brute-force tests, as a second source of shapes.
#[test]
fn remembering_dead_states_changes_no_result_on_generated_patterns() {
    let mut compared = 0;
    for index in 0..CASES {
        let mut g = Gen::new(SEED.wrapping_add(index.wrapping_mul(0x9E37_79B9)));
        let mut pattern = g.pattern();
        pattern.extent = Extent::Search;
        let Some(checked) = compile(pattern) else {
            continue;
        };
        let text: String = (0..4).map(|_| g.text()).collect();
        compared += 1;
        assert_eq!(
            results(&checked, Rule::Sound, &text),
            results(&checked, Rule::Off, &text),
            "case {index}: {text:?}"
        );
    }
    println!("memo: {compared} generated cases compared");
    assert!(compared > CASES / 2);
}

/// A comparison that cannot fail proves nothing.
///
/// `AtTheEnd` (marking offsets `>= e`, not `> e`) is **not** a broken memo
/// for results: a state at `e` can still match only the empty text at `e`,
/// which iteration skips after a match that ends there. It is here to show
/// that, and the two broken memos show what the comparison does catch.
#[test]
fn negative_controls_broken_memos_are_caught() {
    let mut caught = [0_u64; 3];
    let rules = [Rule::IgnorePosition, Rule::OneEarly, Rule::AtTheEnd];
    for (checked, text) in (0..CASES).filter_map(case).chain(hostile()) {
        let truth = results(&checked, Rule::Off, &text);
        for (count, &rule) in caught.iter_mut().zip(&rules) {
            *count += u64::from(results(&checked, rule, &text) != truth);
        }
    }
    println!("memo controls: {rules:?} differed on {caught:?} cases");
    assert!(caught[0] > 100, "{caught:?}");
    assert!(caught[1] > 20, "{caught:?}");
    assert_eq!(caught[2], 0, "marking the end itself lost a result");
}

/// With room for only a few marks, some are recorded and some are not. Every
/// recorded one is still true, so nothing changes.
#[test]
fn a_memo_that_runs_out_of_room_changes_no_result() {
    let (mut partial, mut compared) = (0, 0);
    for (full, text) in hostile() {
        let truth = results(&full, Rule::Off, &text);
        let (_, usage) = full.find_all_under(Rule::Sound, &text).expect("runs");
        for room in [0, 100, 300, 1_000, 3_000] {
            let limits = Limits {
                max_vm_workspace_bytes: usage.workspace_bytes + room,
                ..Limits::default()
            };
            // The same program, held to less memory.
            let tight = full.with_limits(limits);
            assert_eq!(
                results(&tight, Rule::Sound, &text),
                truth,
                "{room}: {text:?}"
            );
            let (_, used) = tight.find_all_under(Rule::Sound, &text).expect("runs");
            assert!(used.memo_bytes <= room, "{} > {room}", used.memo_bytes);
            compared += 1;
            partial += u64::from(used.memo_bytes > 0 && used.memo_bytes < usage.memo_bytes);
        }
    }
    println!("memo: {compared} tight runs, {partial} with a partial memo");
    assert!(partial > 100, "{partial}");
}

/// Under leftmost-first a match cuts only threads of **lower** priority, and
/// none matches after the last one recorded. So every state visited past the
/// match's end was followed until it died, and is dead for later searches too.
/// An argument, not a proof; this is its test.
#[test]
fn remembering_dead_states_changes_no_result_under_leftmost_first() {
    let policy = MatchPolicy::LeftmostFirst;
    let mut compared = 0;
    let mut remembered = 0;
    let mut caught = 0_u64;
    let cases = (0..2 * CASES)
        .filter_map(|index| case_under(policy, index))
        .chain(hostile_under(policy));
    for (index, (checked, text)) in cases.enumerate() {
        compared += 1;
        let truth = results(&checked, Rule::Off, &text);
        assert_eq!(
            results(&checked, Rule::Sound, &text),
            truth,
            "seed {SEED:#x} case {index}: {text:?}"
        );
        let usage = checked.find_all_under(Rule::Sound, &text).expect("runs").1;
        remembered += u64::from(usage.memo_bytes > 0);
        // The control: a memo that forgets which offset it marked.
        caught += u64::from(results(&checked, Rule::IgnorePosition, &text) != truth);
    }
    println!(
        "memo, leftmost-first: {compared} cases compared, {remembered} recorded a dead state, \
         the broken memo differed on {caught}"
    );
    assert!(compared >= 20_000, "{compared}");
    assert!(remembered > compared / 10, "{remembered}");
    assert!(caught > 100, "{caught}");
}

/// The question the start skip asks: could anything from here on be pruned?
#[test]
fn a_memo_says_where_it_may_still_prune() {
    let marked = |rule| {
        let mut memo = Memo::new(rule, u64::MAX);
        memo.begin(0);
        assert!(!memo.may_prune_from(0), "nothing is dead yet");
        memo.visited(1, 200, 100);
        assert!(!memo.may_prune_from(0), "pending marks prune nothing");
        memo.commit();
        memo
    };
    let memo = marked(Rule::Sound);
    // The mark is in block 3, offsets 192..256.
    for at in [0, 192, 200, 201, 255] {
        assert!(memo.may_prune_from(at), "{at}");
    }
    for at in [256, 10_000] {
        assert!(!memo.may_prune_from(at), "{at}");
    }
    // A memo that forgets positions prunes anywhere once it holds a mark.
    assert!(marked(Rule::IgnorePosition).may_prune_from(10_000));
}
