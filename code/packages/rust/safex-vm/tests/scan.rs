//! # `text up to`
//!
//! The VM answers "does a stop begin here?" with an automaton read forward.
//! Its **meaning** is simpler: the shortest text after which a stop begins. So
//! the tests here hold it to that meaning twice over:
//!
//! - the same pattern is written **without** `text up to`, as the unambiguous
//!   regular expression of those shortest texts (built here from a naive
//!   automaton by state elimination), and the two must agree, on the matches
//!   and on whether the pattern is ambiguous at all;
//! - the ambiguity check is held to the brute-force matcher, which reads the
//!   definition literally.

mod support;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use safex_vm::ir::{LineFamily, NodeId};
use safex_vm::{
    CheckedPattern, CompileError, Extent, Ir, Limits, Match, NodeKind, Operation, Pattern,
};
use support::oracle::conflict;
use support::smith::{self, feature, Choices, Config, Tree};

const SEED: u64 = 0x5AFE_2100_0007;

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

fn compile(p: &Pattern) -> CheckedPattern {
    CheckedPattern::compile(p, Limits::default()).unwrap_or_else(|e| panic!("{e}: {p:?}"))
}

fn refused(p: &Pattern) -> CompileError {
    CheckedPattern::compile(p, Limits::default()).expect_err("must be refused")
}

fn every_match(p: &CheckedPattern, text: &str) -> Vec<Match> {
    if p.allowed_operations().allows(Operation::FindAll) {
        p.find_all(text).expect("within budget")
    } else {
        p.find(text).expect("within budget").into_iter().collect()
    }
}

fn spans(p: &CheckedPattern, text: &str) -> Vec<(usize, usize)> {
    every_match(p, text)
        .iter()
        .map(|m| (m.span.start, m.span.end))
        .collect()
}

fn up_to(extent: Extent, stops: &[&str], include: bool) -> Pattern {
    pattern(extent, |ir| ir.scan_up_to(stops, include))
}

// --- Behaviour -----------------------------------------------------------------

#[test]
fn it_stops_where_the_first_stop_begins() {
    let p = compile(&up_to(Extent::AtStart, &["-->"], false));
    assert_eq!(spans(&p, "a - -> b --> c -->"), [(0, 9)]);
    assert_eq!(spans(&p, "-->"), [(0, 0)]);
    assert_eq!(spans(&p, "no arrow --"), []);
    assert_eq!(spans(&p, ""), []);
    let p = compile(&up_to(Extent::AtStart, &["-->"], true));
    assert_eq!(spans(&p, "a - -> b --> c -->"), [(0, 12)]);
    assert_eq!(spans(&p, "-->"), [(0, 3)]);
    assert_eq!(spans(&p, "no arrow --"), []);
}

#[test]
fn a_stop_set_ends_at_whichever_begins_first() {
    let p = compile(&up_to(Extent::Search, &["bb", "c"], true));
    assert_eq!(spans(&p, "aabbaacaa"), [(0, 4), (4, 7)]);
    // Overlapping occurrences of one stop: the first is at 0.
    let p = compile(&up_to(Extent::AtStart, &["aa"], false));
    assert_eq!(spans(&p, "aaa"), [(0, 0)]);
}

#[test]
fn a_stop_that_begins_like_itself_is_not_missed() {
    // The naive matcher that restarts on a mismatch misses all of these.
    let p = compile(&up_to(Extent::AtStart, &["aab"], false));
    assert_eq!(spans(&p, "aaab"), [(0, 1)]);
    assert_eq!(spans(&p, "aaaaaab"), [(0, 4)]);
    let p = compile(&up_to(Extent::AtStart, &["abab"], false));
    assert_eq!(spans(&p, "abaabab"), [(0, 3)]);
}

/// SAFEX21 §5.3: a scan shared between threads that entered it at different
/// places loses this match. `text up to` must be a fact about the position.
#[test]
fn the_aabzaby_regression() {
    let p = pattern(Extent::Search, |ir| {
        let a = ir.literal("a");
        let upto = ir.scan_up_to(&["ab"], true);
        let y = ir.literal("y");
        ir.seq(&[a, upto, y])
    });
    assert_eq!(spans(&compile(&p), "aabzaby"), [(1, 7)]);
}

#[test]
fn a_capture_before_the_stop_holds_the_text_up_to_it() {
    let p = compile(&pattern(Extent::Search, |ir| {
        let open = ir.literal("<");
        let body = ir.scan_up_to(&[">"], false);
        let body = ir.capture("name", body);
        let close = ir.literal(">");
        ir.seq(&[open, body, close])
    }));
    let text = "x <a> <bé<c> <";
    let found: Vec<&str> = every_match(&p, text)
        .iter()
        .map(|m| &text[m.captures[0].clone().unwrap()])
        .collect();
    assert_eq!(found, ["a", "bé<c"]);
}

#[test]
fn each_line_never_looks_past_its_line() {
    let p = compile(&up_to(Extent::EachLine(LineFamily::Safex), &[";"], true));
    assert_eq!(spans(&p, "a;\r\nb\nc;\n;"), [(0, 2), (6, 8), (9, 10)]);
    // A stop with a break in it can never be found within a line.
    let p = compile(&up_to(Extent::EachLine(LineFamily::Safex), &["\n"], false));
    assert_eq!(spans(&p, "a\nb\n"), []);
}

// --- Refusals ------------------------------------------------------------------

/// The stops are priced against what is left of `max_compile_steps` before
/// their automaton is built, and building it is what finds an overlap. So
/// which of the two refusals comes back says on which side of the limit the
/// price fell.
#[test]
fn the_price_of_the_stops_is_held_to_the_compile_budget_exactly() {
    let refusal = |p: &Pattern, max_compile_steps| {
        let limits = Limits {
            max_compile_steps,
            ..Limits::default()
        };
        let e = CheckedPattern::compile(p, limits).expect_err("must be refused");
        e.id.as_str()
    };
    // "ab" and "abab": (6 characters + 1) x (2 different + 1) = 21. A price
    // equal to the limit is within it, so the overlap is what is reported.
    let alone = up_to(Extent::Search, &["ab", "abab"], false);
    assert_eq!(refusal(&alone, 21), "SFX-PRIM-004");
    // After "x", which costs (1 + 1) x (1 + 1) = 4, the total is 25: one over.
    let after = pattern(Extent::Search, |ir| {
        let x = ir.scan_up_to(&["x"], false);
        let both = ir.scan_up_to(&["ab", "abab"], false);
        ir.seq(&[x, both])
    });
    assert_eq!(refusal(&after, 24), "SFX-LIM-004");
}

#[test]
fn overlapping_or_empty_stops_are_refused() {
    for stops in [&["a", "ab"][..], &["ab", "b"], &["abc", "b"], &["ab", "ab"]] {
        let e = refused(&up_to(Extent::Search, stops, false));
        assert_eq!(e.id.as_str(), "SFX-PRIM-004", "{stops:?}");
    }
    for stops in [&[][..], &[""], &["a", ""]] {
        let e = refused(&up_to(Extent::Search, stops, false));
        assert_eq!(e.id.as_str(), "SFX-IR-001", "{stops:?}");
    }
    let long = "a".repeat(1_000_000);
    let e = refused(&up_to(Extent::Search, &[&long], false));
    assert_eq!(e.id.as_str(), "SFX-LIM-004");
}

#[test]
fn ambiguity_around_text_up_to_is_judged_by_what_it_matches() {
    // The scan is functional: the capture ends at the first stop, always.
    compile(&pattern(Extent::Search, |ir| {
        let x = ir.scan_up_to(&[";"], false);
        let x = ir.capture("x", x);
        let semi = ir.literal(";");
        let rest = ir.set(&[('a', 'b')]);
        let rest = ir.repeat(rest, 0, None);
        let rest = ir.capture("y", rest);
        ir.seq(&[x, semi, rest])
    }));
    // So nothing divides two ways around it, though `any*` would.
    compile(&pattern(Extent::WholeText, |ir| {
        let x = ir.scan_up_to(&["ab"], true);
        let x = ir.capture("x", x);
        let y = ir.scan_up_to(&["ab"], true);
        let y = ir.capture("y", y);
        ir.seq(&[x, y])
    }));
    // Two branches matching the same text are still caught.
    let e = refused(&pattern(Extent::WholeText, |ir| {
        let scan = ir.scan_up_to(&[";"], true);
        let plain = ir.literal("a;");
        ir.choice(&[scan, plain])
    }));
    assert_eq!(e.id.as_str(), "SFX-AMBIG-002");
    assert_eq!(e.ambiguity.unwrap().witness, "a;");
    // A difference the scan only shows **after** the match: the witness goes
    // on far enough to hold the stop.
    let p = pattern(Extent::Search, |ir| {
        let a = ir.literal("a");
        let x = ir.scan_up_to(&[";;"], false);
        let x = ir.seq(&[a, x]);
        let x = ir.capture("x", x);
        let y = ir.literal("a");
        let y = ir.capture("y", y);
        ir.choice(&[x, y])
    });
    let e = refused(&p);
    assert_eq!(e.id.as_str(), "SFX-AMBIG-002");
    let found = e.ambiguity.unwrap();
    assert_eq!(found.witness, "a;;");
    assert_eq!(found.readings[0][0], Some(0..1));
    assert_eq!(found.readings[1][1], Some(0..1));
    assert!(conflict(&p, "a;;"));
}

#[test]
fn a_pattern_too_large_to_write_out_is_not_analysed() {
    // One instruction for the VM; the check's form is far larger.
    let limits = Limits {
        max_instructions: 40,
        ..Limits::default()
    };
    let p = up_to(Extent::Search, &["abcdefgh"], false);
    let e = CheckedPattern::compile(&p, limits).expect_err("too large to check");
    assert_eq!(e.id.as_str(), "SFX-LIM-007");
}

// --- The denotation, written out ------------------------------------------------

/// The longest suffix of `read` that is a proper prefix of a stop.
fn overlap(stops: &[String], read: &str) -> String {
    read.char_indices()
        .map(|(i, _)| &read[i..])
        .find(|tail| {
            stops
                .iter()
                .any(|s| s.starts_with(tail) && s.len() > tail.len())
        })
        .unwrap_or("")
        .to_owned()
}

fn union(a: Option<Tree>, b: Tree) -> Tree {
    match a {
        Some(a) => Tree::Choice(vec![a, b]),
        None => b,
    }
}

/// What the expansion is for.
#[derive(Clone, Copy, PartialEq)]
enum Language {
    /// Everything up to and including the first stop.
    Including,
    /// The texts `u` such that the first stop of `u stop` is that final
    /// `stop`: what stands before it.
    Before,
}

/// The language as a regular expression, from the automaton whose states are
/// the partial stops, by eliminating one state after another. A deterministic
/// automaton gives an unambiguous expression.
///
/// `restart` breaks it on purpose: after a mismatch the naive automaton
/// forgets what it had read.
fn written_out(stops: &[String], language: Language, restart: bool) -> Tree {
    let mut states = vec![String::new()];
    let mut letters: Vec<char> = stops.iter().flat_map(|s| s.chars()).collect();
    letters.sort_unstable();
    letters.dedup();
    // Everything that is not a letter of a stop, in canonical ranges.
    let mut others = Vec::new();
    let mut low = 0_u32;
    for &c in &letters {
        if u32::from(c) > low {
            others.push((low, u32::from(c) - 1));
        }
        low = u32::from(c) + 1;
    }
    // The stops of these tests are ASCII, well below the surrogates.
    others.push((low, 0xD7FF));
    others.push((0xE000, 0x10_FFFF));

    // Edges of the generalised automaton: 0 is the entry, 1 the exit, and
    // state `i` is node `i + 2`.
    let mut edges: std::collections::BTreeMap<(usize, usize), Tree> = Default::default();
    let mut add = |from: usize, to: usize, label: Tree| {
        let old = edges.remove(&(from, to));
        edges.insert((from, to), union(old, label));
    };
    add(0, 2, Tree::Seq(Vec::new()));
    let ends_stop = |read: &str| stops.iter().any(|s| read.ends_with(s.as_str()));
    let mut i = 0;
    while i < states.len() {
        let state = states[i].clone();
        let symbols = letters
            .iter()
            .map(|&c| (c, Tree::Literal(c.to_string())))
            .chain([('\u{0}', Tree::Set(others.clone()))]);
        for (c, label) in symbols {
            let read = format!("{state}{c}");
            if ends_stop(&read) {
                if language == Language::Including {
                    add(i + 2, 1, label);
                }
                continue;
            }
            let mut next = overlap(stops, &read);
            if restart && !next.starts_with(&state) {
                next = String::new();
            }
            let to = states.iter().position(|s| *s == next).unwrap_or_else(|| {
                states.push(next.clone());
                states.len() - 1
            });
            add(i + 2, to + 2, label);
        }
        if language == Language::Before {
            // May `stop` follow from here, ending the first occurrence?
            let whole = format!("{state}{}", stops[0]);
            let first = whole
                .char_indices()
                .map(|(j, c)| &whole[..j + c.len_utf8()])
                .find(|read| ends_stop(read));
            if first == Some(whole.as_str()) {
                add(i + 2, 1, Tree::Seq(Vec::new()));
            }
        }
        i += 1;
    }

    for k in (2..states.len() + 2).rev() {
        let around = edges.remove(&(k, k));
        let into: Vec<(usize, Tree)> = edges
            .iter()
            .filter(|((_, to), _)| *to == k)
            .map(|((from, _), t)| (*from, t.clone()))
            .collect();
        let out: Vec<(usize, Tree)> = edges
            .iter()
            .filter(|((from, _), _)| *from == k)
            .map(|((_, to), t)| (*to, t.clone()))
            .collect();
        edges.retain(|&(from, to), _| from != k && to != k);
        for (from, a) in &into {
            for (to, b) in &out {
                let mut steps = vec![a.clone()];
                if let Some(around) = &around {
                    steps.push(Tree::Repeat(Box::new(around.clone()), 0, None));
                }
                steps.push(b.clone());
                let old = edges.remove(&(*from, *to));
                edges.insert((*from, *to), union(old, Tree::Seq(steps)));
            }
        }
    }
    // No path at all: a set that matches nothing does not exist in the IR, and
    // every stop set has at least one path.
    edges.remove(&(0, 1)).expect("some text reaches a stop")
}

/// A random stop set over `a` and `b`, PRIM-004 respected.
fn stop_set(c: &mut Seeded) -> Vec<String> {
    let mut stops: Vec<String> = Vec::new();
    let count = if c.below(3) == 0 { 2 } else { 1 };
    while stops.len() < count {
        let length = 1 + c.below(3);
        let stop: String = (0..length)
            .map(|_| if c.below(2) == 0 { 'a' } else { 'b' })
            .collect();
        if !stops
            .iter()
            .any(|s| s.contains(&stop) || stop.contains(s.as_str()))
        {
            stops.push(stop);
        } else if c.below(4) == 0 {
            break;
        }
    }
    stops
}

/// A small neighbour of the step under test: no `text up to` of its own.
fn neighbour(c: &mut Seeded) -> Tree {
    let config = Config {
        depth: 2 + c.below(2) as u32,
        features: feature::ALL & !feature::SCAN,
        ..Config::default()
    };
    if c.below(3) == 0 {
        return Tree::Seq(Vec::new());
    }
    smith::tree(c, &config)
}

/// The same surroundings around both ways of writing the step.
fn case(c: &mut Seeded, restart: bool) -> (Tree, Tree, Extent) {
    let mut stops = stop_set(c);
    let include = c.below(2) == 0;
    let (scan, expanded) = if include {
        let scan = Tree::Scan(stops.clone(), true);
        (scan, written_out(&stops, Language::Including, restart))
    } else {
        stops.truncate(1);
        let stop = Tree::Literal(stops[0].clone());
        let scan = Tree::Scan(stops.clone(), false);
        let before = written_out(&stops, Language::Before, restart);
        let captured = c.below(2) == 0;
        let wrap = |t: Tree| {
            let t = if captured {
                Tree::Capture("x".into(), Box::new(t))
            } else {
                t
            };
            Tree::Seq(vec![t, stop.clone()])
        };
        (wrap(scan), wrap(before))
    };
    let (before, after, other) = (neighbour(c), neighbour(c), neighbour(c));
    let shape = c.below(5);
    let around = |step: Tree| {
        let step = match shape {
            0 => Tree::Choice(vec![step, other.clone()]),
            1 => Tree::Repeat(Box::new(step), 0, Some(1)),
            2 => Tree::Repeat(Box::new(step), 0, Some(2)),
            _ => step,
        };
        let mut tree = Tree::Seq(vec![before.clone(), step, after.clone()]);
        tree.sanitize();
        tree
    };
    (around(scan), around(expanded), smith::extent(c))
}

fn text(c: &mut Seeded) -> String {
    let length = c.below(14);
    (0..length)
        .map(|_| match c.below(10) {
            0..=3 => 'a',
            4..=7 => 'b',
            8 => 'c',
            _ => ['\n', '\r', 'é'][c.below(3) as usize],
        })
        .collect()
}

#[derive(Default, Debug)]
struct Counts {
    same: u64,
    both_ambiguous: u64,
    over_budget: u64,
    differing: u64,
    matches: u64,
}

fn expansion_property(cases: u64, restart: bool) -> Counts {
    let mut counts = Counts::default();
    for index in 0..cases {
        let mut c = seeded(index);
        let (scan, expanded, extent) = case(&mut c, restart);
        let compile = |t: &Tree| CheckedPattern::compile(&t.pattern(extent), Limits::default());
        let (a, b) = (compile(&scan), compile(&expanded));
        let over = |r: &Result<CheckedPattern, CompileError>| {
            r.as_ref()
                .is_err_and(|e| e.id.as_str().starts_with("SFX-LIM-"))
        };
        if over(&a) || over(&b) {
            counts.over_budget += 1;
            continue;
        }
        match (a, b) {
            (Ok(a), Ok(b)) => {
                let mut differs = false;
                for _ in 0..8 {
                    let text = text(&mut c);
                    let found = every_match(&a, &text);
                    counts.matches += found.len() as u64;
                    let other = every_match(&b, &text);
                    if found != other {
                        assert!(
                            restart,
                            "case {index} {text:?}: {found:?} / {other:?}: {scan:?}"
                        );
                        differs = true;
                    }
                }
                counts.differing += u64::from(differs);
                counts.same += u64::from(!differs);
            }
            (Err(a), Err(b)) => {
                for e in [&a, &b] {
                    assert!(e.id.as_str().starts_with("SFX-AMBIG-"), "{e}: {scan:?}");
                }
                counts.both_ambiguous += 1;
            }
            (a, b) => {
                assert!(
                    restart,
                    "case {index}: {:?} / {:?}: {extent:?} {scan:?}",
                    a.map(drop),
                    b.map(drop)
                );
                counts.differing += 1;
            }
        }
    }
    counts
}

const CASES: u64 = 8_000;

#[test]
fn text_up_to_is_its_denotation_written_out() {
    let counts = expansion_property(CASES, false);
    println!("scan expansion, seed {SEED:#x}: {CASES} cases, {counts:?}");
    assert_eq!(counts.differing, 0);
    assert!(counts.same > CASES / 2, "{counts:?}");
    assert!(counts.both_ambiguous > CASES / 50, "{counts:?}");
    assert!(counts.over_budget < CASES / 20, "{counts:?}");
    assert!(counts.matches > CASES, "{counts:?}");
}

/// The control: written out with the naive matcher, the two must differ.
#[test]
fn negative_control_a_naive_automaton_is_caught() {
    let counts = expansion_property(CASES, true);
    println!("scan expansion control: {counts:?}");
    assert!(counts.differing > CASES / 100, "{counts:?}");
}

// --- The ambiguity check against brute force ------------------------------------

fn every_text(alphabet: &[char], longest: u32) -> Vec<String> {
    let mut texts = vec![String::new()];
    let mut from = 0;
    for _ in 0..longest {
        let to = texts.len();
        for i in from..to {
            for &c in alphabet {
                texts.push(format!("{}{c}", texts[i]));
            }
        }
        from = to;
    }
    texts
}

fn has_scan(p: &Pattern) -> bool {
    p.nodes
        .iter()
        .any(|n| matches!(n.kind, NodeKind::ScanUpTo { .. }))
}

/// Accepted means no text has two results; a witness means that text has.
#[test]
fn the_check_agrees_with_brute_force_around_text_up_to() {
    let texts = every_text(&['a', 'b', 'c', '\n'], 5);
    let (mut accepted, mut ambiguous, mut tails, mut over, mut index) = (0, 0, 0, 0, 0_u64);
    while accepted + ambiguous < 3_000 {
        index += 1;
        let mut c = seeded(index ^ 0x00AB_0000);
        let mut config = Config {
            depth: 3,
            features: feature::ALL & !feature::UNICODE,
            ..Config::default()
        };
        if c.below(2) == 0 {
            config = config.swarm(&mut c);
            config.features |= feature::SCAN;
        }
        let tree = smith::tree(&mut c, &config);
        let p = tree.pattern(smith::extent(&mut c));
        if !has_scan(&p) {
            continue;
        }
        match CheckedPattern::compile(&p, Limits::default()) {
            Ok(_) => {
                accepted += 1;
                for text in &texts {
                    assert!(
                        !conflict(&p, text),
                        "case {index}: missed on {text:?}: {p:?}"
                    );
                }
            }
            Err(e) => {
                if let Some(found) = &e.ambiguity {
                    ambiguous += 1;
                    assert!(
                        conflict(&p, &found.witness),
                        "case {index}: false witness {:?}: {p:?}",
                        found.witness
                    );
                    // A witness longer than what the readings cover.
                    let used = found.readings.iter().flatten().flatten().map(|r| r.end);
                    tails += u64::from(used.max().is_some_and(|m| m < found.witness.len()));
                } else {
                    assert_eq!(e.id.as_str(), "SFX-LIM-007", "{e}: {p:?}");
                    over += 1;
                }
            }
        }
    }
    println!(
        "scan ambiguity: {accepted} accepted (each against {} texts), {ambiguous} witnesses \
         confirmed ({tails} with text past a capture), {over} not analysed",
        texts.len()
    );
    assert!(accepted > 500 && ambiguous > 100, "{accepted} {ambiguous}");
    assert!(over < 100, "{over}");
}

/// Regression: what a `text up to` left **before** a choice binds the two
/// readers the check sends into its branches. Here no `b` can follow the
/// empty scan, so `b` or `b` is never reached after it.
#[test]
fn an_obligation_made_before_a_choice_binds_its_branches() {
    let p = pattern(Extent::WholeText, |ir| {
        let a = ir.scan_up_to(&["a"], false);
        let x = ir.literal("b");
        let y = ir.literal("b");
        let either = ir.choice(&[x, y]);
        let either = ir.capture("x", either);
        ir.seq(&[a, either])
    });
    let checked = compile(&p);
    assert!(!checked.is_match("b").unwrap());
}
