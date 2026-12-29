//! `X, except Y` with a list of literals (SAFEX20 §4.9), built as a product
//! at compile time.
//!
//! The strongest control here is [`Oracle`]: a small evaluator of the tree that
//! works out, for every start, every end a node can reach, and takes a span
//! away when its text is listed. It shares nothing with the lowering or the
//! product.

use safex_vm::ir::{AmbiguityPolicy, LineFamily, MatchPolicy, PositionKind};
use safex_vm::{
    except_prefix_traps, modelled_step_bound, CheckedPattern, DiagnosticId, Extent, Ir, Limits,
    NodeId, NodeKind, Pattern, PrefixTrap, Untried,
};
use std::collections::BTreeSet;

fn pattern(extent: Extent, f: impl FnOnce(&mut Ir) -> NodeId) -> Pattern {
    let mut ir = Ir::new();
    let root = f(&mut ir);
    ir.finish(root, extent)
}

fn compiled(p: &Pattern) -> CheckedPattern {
    CheckedPattern::compile(p, Limits::default()).unwrap_or_else(|e| panic!("{e}: {p:?}"))
}

fn id_with(p: &Pattern, limits: Limits) -> &'static str {
    match CheckedPattern::compile(p, limits) {
        Ok(_) => "accepted",
        Err(e) => e.id.as_str(),
    }
}

fn id(p: &Pattern) -> &'static str {
    id_with(p, Limits::default())
}

const LOWER: &[(char, char)] = &[('a', 'z')];
const WORD: &[(char, char)] = &[('0', '9'), ('A', 'Z'), ('_', '_'), ('a', 'z')];
const EACH_LINE: Extent = Extent::EachLine(LineFamily::Safex);

/// One or more characters of `set`.
fn some(ir: &mut Ir, set: &[(char, char)]) -> NodeId {
    let set = ir.set(set);
    ir.repeat(set, 1, None)
}

/// A literal, or a choice of literals.
fn list(ir: &mut Ir, words: &[&str]) -> NodeId {
    let mut arms: Vec<NodeId> = words.iter().map(|w| ir.literal(w)).collect();
    if arms.len() == 1 {
        arms.remove(0)
    } else {
        ir.choice(&arms)
    }
}

/// `letters, except one of words`.
fn letters_except(ir: &mut Ir, words: &[&str]) -> NodeId {
    let letters = some(ir, LOWER);
    let excluded = list(ir, words);
    ir.except(letters, excluded)
}

/// The SafeX form of `(?<!\w)(?!WORD(?!\w))\w+(?!\w)`: a whole word that is
/// none of `words`.
fn word_except(ir: &mut Ir, words: &[&str]) -> NodeId {
    let left = ir.set(WORD);
    let before = ir.context(true, true, left);
    let child = some(ir, WORD);
    let excluded = list(ir, words);
    let block = ir.except(child, excluded);
    let right = ir.set(WORD);
    let after = ir.context(false, true, right);
    ir.seq(&[before, block, after])
}

fn spans(p: &CheckedPattern, text: &str) -> Vec<String> {
    let found = p.find_all(text).expect("within budget");
    found
        .iter()
        .map(|m| text[m.span.clone()].to_owned())
        .collect()
}

#[test]
fn a_whole_text_is_any_but_the_listed_ones() {
    let p = compiled(&pattern(Extent::WholeText, |ir| {
        letters_except(ir, &["foo", "for", "f"])
    }));
    for yes in ["a", "fo", "fooo", "forx", "ffoo", "oof"] {
        assert_eq!(p.is_match(yes), Ok(true), "{yes}");
    }
    for no in ["", "f", "foo", "for", "foo1", "Foo"] {
        assert_eq!(p.is_match(no), Ok(false), "{no}");
    }
}

/// The job `(?!foo\b)\w+` does.
#[test]
fn a_whole_word_that_is_not_a_keyword() {
    let p = compiled(&pattern(Extent::Search, |ir| {
        word_except(ir, &["if", "for"])
    }));
    assert_eq!(
        spans(&p, "if x for foray iff  xif _for for9 for"),
        ["x", "foray", "iff", "xif", "_for", "for9"]
    );
    assert_eq!(p.find("if for"), Ok(None));
}

/// A block is a step like any other: it may be repeated and followed.
#[test]
fn a_block_can_be_repeated_and_followed() {
    let p = compiled(&pattern(Extent::WholeText, |ir| {
        let block = letters_except(ir, &["no"]);
        let space = ir.literal(" ");
        let one = ir.seq(&[block, space]);
        let many = ir.repeat(one, 1, Some(3));
        let end = ir.literal("end");
        ir.seq(&[many, end])
    }));
    assert_eq!(p.is_match("a nob end"), Ok(true));
    assert_eq!(p.is_match("n a o end"), Ok(true));
    assert_eq!(p.is_match("a no end"), Ok(false));
    assert_eq!(p.is_match("no end"), Ok(false));
}

/// With `text up to` or a window in the pattern, the check reads a written-out
/// form of the program, which holds the same blocks.
#[test]
fn blocks_work_beside_scans_windows_and_empty_repetitions() {
    let p = compiled(&pattern(Extent::Search, |ir| {
        let name = word_except(ir, &["rem"]);
        let colon = ir.literal(":");
        let value = ir.scan_up_to(&[";"], false);
        let kept = ir.capture("value", value);
        let never = letters_except(ir, &["x"]);
        let never = ir.repeat(never, 0, Some(0));
        ir.seq(&[name, colon, kept, never])
    }));
    let text = "rem:1; key:two;";
    let found = p.find(text).expect("within budget").expect("a match");
    assert_eq!(&text[found.span], "key:two");

    // The copies of a repeated block share their class tables.
    let twice = compiled(&pattern(Extent::WholeText, |ir| {
        let block = letters_except(ir, &["ab"]);
        let dot = ir.literal(".");
        let one = ir.seq(&[block, dot]);
        ir.repeat(one, 3, Some(3))
    }));
    assert_eq!(twice.is_match("a.b.abc."), Ok(true));
    assert_eq!(twice.is_match("a.ab.abc."), Ok(false));
}

/// The keyword-or-identifier choice is refused as overlapping until the
/// identifier excludes the keyword.
#[test]
fn excluding_the_keyword_removes_the_overlap() {
    let keyword = |exclude: bool| {
        pattern(Extent::WholeText, |ir| {
            let word = ir.literal("if");
            let name = if exclude {
                letters_except(ir, &["if"])
            } else {
                some(ir, LOWER)
            };
            ir.choice(&[word, name])
        })
    };
    assert_eq!(id(&keyword(false)), "SFX-AMBIG-002");
    assert_eq!(id(&keyword(true)), "accepted");
}

/// Each side is checked on its own, because in the product their choices are
/// no longer visible.
#[test]
fn overlapping_branches_inside_either_side_are_still_reported() {
    let in_child = pattern(Extent::Search, |ir| {
        let a = ir.literal("a");
        let set = ir.set(&[('a', 'b')]);
        let child = ir.choice(&[a, set]);
        let excluded = ir.literal("b");
        ir.except(child, excluded)
    });
    let error = CheckedPattern::compile(&in_child, Limits::default()).unwrap_err();
    assert_eq!(error.id.as_str(), "SFX-AMBIG-002");
    // The diagnostic names nodes of the whole pattern, not of the side alone.
    let found = error.ambiguity.expect("a witness");
    assert_eq!(found.witness, "a");
    let mut steps = found.steps.map(|s| s.node);
    steps.sort_by_key(|n| n.0);
    assert_eq!(steps, [NodeId(0), NodeId(1)]);

    let in_list = pattern(Extent::Search, |ir| letters_except(ir, &["no", "no"]));
    assert_eq!(id(&in_list), "SFX-AMBIG-002");

    let mut report = in_child;
    report.policies.ambiguity = AmbiguityPolicy::Report;
    assert_eq!(id(&report), "accepted");
}

/// Overlap outside the block is judged on the product, as before.
#[test]
fn neighbouring_overlap_is_still_reported() {
    let p = pattern(Extent::WholeText, |ir| {
        let block = letters_except(ir, &["q"]);
        let first = ir.capture("first", block);
        let letters = some(ir, LOWER);
        let rest = ir.capture("rest", letters);
        ir.seq(&[first, rest])
    });
    assert_eq!(id(&p), "SFX-AMBIG-001");
}

#[test]
fn the_check_budgets_cover_the_side_checks() {
    let p = pattern(Extent::Search, |ir| letters_except(ir, &["if"]));
    let none = Limits {
        max_ambiguity_check_steps: 0,
        ..Limits::default()
    };
    assert_eq!(id_with(&p, none), "SFX-LIM-007");
}

#[test]
fn nothing_but_plain_steps_goes_inside() {
    let inside = |f: &dyn Fn(&mut Ir) -> NodeId| {
        id(&pattern(Extent::WholeText, |ir| {
            let child = f(ir);
            let excluded = ir.literal("b");
            ir.except(child, excluded)
        }))
    };
    let capture = |ir: &mut Ir| {
        let a = ir.literal("a");
        ir.capture("x", a)
    };
    assert_eq!(inside(&capture), "SFX-IR-003");
    assert_eq!(inside(&|ir| ir.scan_up_to(&["z"], false)), "SFX-IR-003");
    let window = |ir: &mut Ir| {
        let a = ir.literal("a");
        ir.context(false, false, a)
    };
    assert_eq!(inside(&window), "SFX-IR-003");
    assert_eq!(inside(&|ir| letters_except(ir, &["a"])), "SFX-IR-003");
    let nested = |ir: &mut Ir| {
        let a = ir.set(LOWER);
        ir.nested('(', ')', 2, a)
    };
    assert_eq!(inside(&nested), "SFX-IR-003");
}

/// The excluded side is a list of literals for now.
#[test]
fn an_excluded_side_that_is_not_a_list_is_not_implemented() {
    let with = |f: &dyn Fn(&mut Ir) -> NodeId| {
        id(&pattern(Extent::WholeText, |ir| {
            let child = some(ir, LOWER);
            let excluded = f(ir);
            ir.except(child, excluded)
        }))
    };
    assert_eq!(with(&|ir| ir.set(LOWER)), "SFX-M1-001");
    assert_eq!(with(&|ir| some(ir, LOWER)), "SFX-M1-001");
    let sequence = |ir: &mut Ir| {
        let a = ir.literal("a");
        ir.seq(&[a])
    };
    assert_eq!(with(&sequence), "SFX-M1-001");
    let choice_of_set = |ir: &mut Ir| {
        let a = ir.literal("a");
        let b = ir.set(LOWER);
        ir.choice(&[a, b])
    };
    assert_eq!(with(&choice_of_set), "SFX-M1-001");
    // A choice of choices of literals is still a list.
    let nested = |ir: &mut Ir| {
        let inner = list(ir, &["a", "b"]);
        let c = ir.literal("c");
        ir.choice(&[inner, c])
    };
    assert_eq!(with(&nested), "accepted");
}

/// The per-side overlap checks do not run on the path that `the same text as`
/// takes, so the two are refused together.
#[test]
fn except_with_the_same_text_as_is_not_implemented() {
    let p = pattern(Extent::WholeText, |ir| {
        let a = ir.literal("a");
        let x = ir.capture("x", a);
        let block = letters_except(ir, &["if"]);
        let space = ir.literal(" ");
        let other = ir.literal(" ");
        let again = ir.same_text("x");
        ir.seq(&[x, space, block, other, again])
    });
    assert_eq!(id(&p), "SFX-M1-001");
}

#[test]
fn a_block_that_excludes_everything_matches_nothing() {
    for extent in [Extent::WholeText, Extent::Search, EACH_LINE] {
        let p = compiled(&pattern(extent, |ir| {
            let child = list(ir, &["a", "ab"]);
            let excluded = list(ir, &["ab", "a"]);
            ir.except(child, excluded)
        }));
        for text in ["", "a", "ab", "b", " a "] {
            assert_eq!(p.find(text), Ok(None), "{extent:?} {text:?}");
        }
    }
}

#[test]
fn leftmost_first_keeps_the_order_of_the_childs_branches() {
    let mut p = pattern(Extent::Search, |ir| {
        let short = ir.literal("a");
        let long = ir.literal("ab");
        let child = ir.choice(&[short, long]);
        let excluded = ir.literal("b");
        ir.except(child, excluded)
    });
    p.policies.match_policy = MatchPolicy::LeftmostFirst;
    p.policies.ambiguity = AmbiguityPolicy::Report;
    let found = compiled(&p).find("ab").expect("within budget");
    assert_eq!(found.map(|m| m.span), Some(0..1));
}

// --- Admission ------------------------------------------------------------

/// `letters, except "if"`: two trie characters, so 4 states. The child is 4
/// instructions, 2 of them classes (one copy of the set, and the loop's), so
/// the bound is `2·4·4 + 6·2·3 + 2 = 70`, and the program adds two anchors and
/// `Match`.
#[test]
fn the_state_and_instruction_budgets_are_exact() {
    let p = pattern(Extent::WholeText, |ir| letters_except(ir, &["if"]));
    let states = |max_determinization_states| Limits {
        max_determinization_states,
        ..Limits::default()
    };
    assert_eq!(id_with(&p, states(4)), "accepted");
    assert_eq!(id_with(&p, states(3)), "SFX-LIM-004");
    assert_eq!(id_with(&p, states(0)), "SFX-LIM-004");
    let instructions = |max_instructions| Limits {
        max_instructions,
        ..Limits::default()
    };
    assert_eq!(id_with(&p, instructions(73)), "accepted");
    assert_eq!(id_with(&p, instructions(72)), "SFX-LIM-004");
}

/// The states are summed over the blocks of a pattern.
#[test]
fn the_state_budget_is_shared_by_all_blocks() {
    let p = pattern(Extent::WholeText, |ir| {
        let one = letters_except(ir, &["if"]);
        let space = ir.literal(" ");
        let two = letters_except(ir, &["do"]);
        ir.seq(&[one, space, two])
    });
    let states = |max_determinization_states| Limits {
        max_determinization_states,
        ..Limits::default()
    };
    assert_eq!(id_with(&p, states(8)), "accepted");
    assert_eq!(id_with(&p, states(7)), "SFX-LIM-004");
}

/// A large list over a large class is refused from its bound, before the
/// product is built.
#[test]
fn an_oversized_product_is_refused() {
    let words: Vec<String> = (0..600).map(|i| format!("word{i:05}")).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let p = pattern(Extent::Search, |ir| letters_except(ir, &words));
    assert_eq!(id(&p), "SFX-LIM-004");
}

/// The bytes of the class tables are part of the price.
#[test]
fn class_tables_are_priced_in_bytes() {
    let p = pattern(Extent::WholeText, |ir| letters_except(ir, &["if"]));
    let bytes = |max_program_bytes| Limits {
        max_program_bytes,
        ..Limits::default()
    };
    // 4 states × (1 range + 1) for each of the child's one set: 8 ranges at 24
    // bytes, besides the set itself and the instructions.
    let mut need = 1;
    while id_with(&p, bytes(need)) != "accepted" {
        need += 1;
    }
    assert!(need >= (8 + 1) * 24 + 73 * 16, "{need}");
    assert_eq!(id_with(&p, bytes(need - 1)), "SFX-LIM-004");
}

// --- Cost -----------------------------------------------------------------

#[test]
fn steps_stay_within_the_modelled_bound_and_the_start_skip_changes_nothing() {
    let p = pattern(Extent::Search, |ir| {
        let at = ir.literal("#");
        let block = letters_except(ir, &["include", "if"]);
        ir.seq(&[at, block])
    });
    let checked = compiled(&p);
    let text = format!("{}#if#include#define", "x ".repeat(500));
    let (found, usage) = checked.find_with_usage(&text).expect("within budget");
    let found = found.expect("`#i` is a proper part of `#if`");
    assert_eq!(&text[found.span], "#i");
    let bound =
        modelled_step_bound(checked.weighted_size(), text.chars().count() as u64).expect("fits");
    assert!(usage.steps <= bound, "{} > {bound}", usage.steps);
    let plain = compiled(&p).without_start_skip();
    let (same, without) = plain.find_with_usage(&text).expect("within budget");
    assert_eq!(
        same.map(|m| m.span),
        checked.find(&text).unwrap().map(|m| m.span)
    );
    assert_eq!(usage.peak_threads, without.peak_threads);
    assert!(usage.steps <= without.steps);
}

/// Twice the text costs about twice the steps: one thread per instruction, as
/// anywhere else.
#[test]
fn a_block_costs_linear_time() {
    let p = compiled(&pattern(Extent::Search, |ir| {
        word_except(ir, &["if", "for", "while"])
    }));
    let steps = |n: usize| {
        let text = "for if while ".repeat(n);
        let (found, usage) = p.find_with_usage(&text).expect("within budget");
        assert_eq!(found, None);
        usage.steps
    };
    let (small, large) = (steps(100), steps(200));
    assert!(large <= small * 2 + 64, "{small} then {large}");
}

#[test]
fn generated_examples_never_hold_an_excluded_text() {
    use safex_vm::generate::{GenerationLimits, Generator, Rng};
    struct Count(u64);
    impl Rng for Count {
        fn below(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
            (self.0 >> 33) % n
        }
    }
    let p = pattern(Extent::WholeText, |ir| {
        let child = list(ir, &["if", "of", "is"]);
        let excluded = ir.literal("of");
        ir.except(child, excluded)
    });
    let generator = Generator::new(&p, Limits::default(), GenerationLimits::default()).unwrap();
    let examples = generator.examples(&mut Count(7)).unwrap();
    let texts: BTreeSet<&str> = examples.examples.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, BTreeSet::from(["if", "is"]));
}

// --- The prefix trap ------------------------------------------------------

fn traps(p: &Pattern) -> Vec<PrefixTrap> {
    except_prefix_traps(p, Limits::default()).expect("compiles")
}

/// The behaviour is deliberate and pinned: `except` removes the span `foo`,
/// not the place where `foo` is written.
#[test]
fn a_search_finds_a_part_of_the_excluded_word_and_says_so() {
    let p = pattern(Extent::Search, |ir| letters_except(ir, &["foo"]));
    let found = compiled(&p).find("foo").expect("within budget");
    assert_eq!(found.map(|m| m.span), Some(0..2));

    let found = traps(&p);
    assert_eq!(found.len(), 1);
    assert_eq!(PrefixTrap::ID, "SFX-PRIM-010-W");
    assert_eq!(found[0].excluded, "foo");
    assert_eq!(found[0].returned, Ok(0..2));
    assert_eq!(found[0].path, Vec::<usize>::new());

    // At the start of the text the same happens.
    let mut at_start = p.clone();
    at_start.extent = Extent::AtStart;
    assert_eq!(traps(&at_start)[0].returned, Ok(0..2));
    // Whole spans cannot be walked around.
    for extent in [Extent::WholeText, EACH_LINE] {
        let mut fixed = p.clone();
        fixed.extent = extent;
        assert_eq!(traps(&fixed), []);
    }
}

#[test]
fn a_whole_word_is_not_a_trap() {
    let p = pattern(Extent::Search, |ir| word_except(ir, &["foo"]));
    assert_eq!(traps(&p), []);
}

/// What counts as holding the block in place.
#[test]
fn which_neighbours_close_the_gap() {
    let around = |extent, before: Option<&str>, after: Option<&str>| {
        pattern(extent, |ir| {
            let mut steps: Vec<NodeId> = before.map(|t| ir.literal(t)).into_iter().collect();
            steps.push(letters_except(ir, &["foo"]));
            steps.extend(after.map(|t| ir.literal(t)));
            ir.seq(&steps)
        })
    };
    let search = Extent::Search;
    assert_eq!(traps(&around(search, Some("="), Some(";"))), []);
    assert_eq!(traps(&around(Extent::AtStart, None, Some(";"))), []);
    // In a search a step after it still lets the start move: `oo;` is found in
    // `foo;`. A step before it still lets the end move.
    let after = around(search, None, Some(";"));
    assert_eq!(traps(&after).len(), 1);
    let found = compiled(&after).find("foo;").expect("within budget");
    assert_eq!(found.map(|m| m.span), Some(1..4));
    assert_eq!(traps(&around(search, Some("="), None)).len(), 1);

    // A step that can match nothing holds nothing.
    let optional = pattern(Extent::AtStart, |ir| {
        let block = letters_except(ir, &["foo"]);
        let semi = ir.literal(";");
        let maybe = ir.repeat(semi, 0, Some(1));
        ir.seq(&[block, maybe])
    });
    assert_eq!(traps(&optional).len(), 1);
    // A position test does.
    let ended = pattern(Extent::AtStart, |ir| {
        let block = letters_except(ir, &["foo"]);
        let end = ir.position(PositionKind::EndOfText);
        ir.seq(&[block, end])
    });
    assert_eq!(traps(&ended), []);
}

/// No warning without an example: nothing in `foo` is a number.
#[test]
fn a_block_that_cannot_match_inside_the_word_is_not_a_trap() {
    let p = pattern(Extent::Search, |ir| {
        let child = some(ir, &[('0', '9')]);
        let excluded = ir.literal("foo");
        ir.except(child, excluded)
    });
    assert_eq!(traps(&p), []);
}

/// A budget that runs out gives a warning without an example, never silence.
#[test]
fn an_undecided_trial_still_warns() {
    let p = pattern(Extent::Search, |ir| letters_except(ir, &["foo"]));
    let limits = Limits {
        max_match_steps: 1,
        ..Limits::default()
    };
    let found = except_prefix_traps(&p, limits).expect("compiles");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].returned, Err(Untried::OutOfBudget));
}

#[test]
fn the_trap_check_refuses_what_compile_refuses() {
    let p = pattern(Extent::Search, |ir| {
        let child = some(ir, LOWER);
        let excluded = ir.set(LOWER);
        ir.except(child, excluded)
    });
    let error = except_prefix_traps(&p, Limits::default()).unwrap_err();
    assert_eq!(error.id.as_str(), "SFX-M1-001");
}

// --- The oracle -----------------------------------------------------------

/// Every end the node can reach from `at`, by the definition of each node.
struct Oracle<'a> {
    pattern: &'a Pattern,
    text: &'a [char],
}

impl Oracle<'_> {
    fn words(&self, node: NodeId, out: &mut BTreeSet<String>) {
        match &self.pattern.nodes[node.0].kind {
            NodeKind::Literal { text, .. } => {
                out.insert(text.clone());
            }
            NodeKind::Choice(c) => c.iter().for_each(|&c| self.words(c, out)),
            other => panic!("{other:?}"),
        }
    }

    fn ends(&self, node: NodeId, at: usize) -> BTreeSet<usize> {
        let text = self.text;
        let word = |c: Option<&char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_');
        match &self.pattern.nodes[node.0].kind {
            NodeKind::Literal { text: want, .. } => {
                let end = at + want.chars().count();
                let same = end <= text.len() && want.chars().eq(text[at..end].iter().copied());
                same.then_some(end).into_iter().collect()
            }
            NodeKind::Set { ranges } => {
                let inside = text
                    .get(at)
                    .is_some_and(|&c| ranges.iter().any(|&(a, b)| (a..=b).contains(&u32::from(c))));
                inside.then_some(at + 1).into_iter().collect()
            }
            NodeKind::Seq(children) => children.iter().fold(BTreeSet::from([at]), |from, &c| {
                from.iter().flat_map(|&at| self.ends(c, at)).collect()
            }),
            NodeKind::Choice(children) => children.iter().flat_map(|&c| self.ends(c, at)).collect(),
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let mut from = BTreeSet::from([at]);
                let mut out = BTreeSet::new();
                // Past the text's length, further rounds reach nothing new.
                let most = max.unwrap_or(*min + text.len() as u32 + 1);
                for round in 0..=most {
                    if round >= *min {
                        out.extend(from.iter().copied());
                    }
                    if round < most {
                        from = from.iter().flat_map(|&at| self.ends(*child, at)).collect();
                    }
                }
                out
            }
            NodeKind::Position(kind) => {
                let before = at.checked_sub(1).map(|i| &text[i]);
                let after = text.get(at);
                let holds = match kind {
                    PositionKind::StartOfText | PositionKind::StartOfLine(_) => at == 0,
                    PositionKind::EndOfText | PositionKind::EndOfLine(_) => at == text.len(),
                    PositionKind::WordBoundary => word(before) != word(after),
                    PositionKind::NotWordBoundary => word(before) == word(after),
                    other => panic!("{other:?}"),
                };
                holds.then_some(at).into_iter().collect()
            }
            NodeKind::Except { child, excluded } => {
                let mut listed = BTreeSet::new();
                self.words(*excluded, &mut listed);
                let mut ends = self.ends(*child, at);
                ends.retain(|&end| !listed.contains(&text[at..end].iter().collect::<String>()));
                ends
            }
            other => panic!("{other:?}"),
        }
    }
}

/// What the definition says `find` returns, in character offsets.
fn expected(p: &Pattern, text: &[char]) -> Option<(usize, usize)> {
    let oracle = Oracle { pattern: p, text };
    match p.extent {
        Extent::WholeText => oracle
            .ends(p.root, 0)
            .contains(&text.len())
            .then_some((0, text.len())),
        Extent::AtStart => oracle.ends(p.root, 0).last().map(|&end| (0, end)),
        Extent::Search => {
            (0..=text.len()).find_map(|at| oracle.ends(p.root, at).last().map(|&end| (at, end)))
        }
        Extent::EachLine(_) => {
            // The alphabet's only break is LF. Each line stands on its own,
            // an empty one after a final break included.
            let mut start = 0;
            for line in text.split(|&c| c == '\n') {
                let whole = Oracle {
                    pattern: p,
                    text: line,
                };
                if whole.ends(p.root, 0).contains(&line.len()) {
                    return Some((start, start + line.len()));
                }
                start += line.len() + 1;
            }
            None
        }
    }
}

/// Every string over `alphabet` of at most `length` characters.
fn strings(alphabet: &[char], length: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut from = 0;
    for _ in 0..length {
        let to = out.len();
        for i in from..to {
            for &c in alphabet {
                let mut next = out[i].clone();
                next.push(c);
                out.push(next);
            }
        }
        from = to;
    }
    out
}

/// A seeded generator, so that a failure can be run again.
struct Draw(u64);

impl Draw {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        (self.0 >> 33) % n
    }

    fn word(&mut self) -> String {
        (0..1 + self.below(3))
            .map(|_| ['a', 'b', ' '][self.below(3) as usize])
            .collect()
    }

    fn child(&mut self, ir: &mut Ir, depth: u32) -> NodeId {
        let kinds = if depth == 0 { 3 } else { 7 };
        match self.below(kinds) {
            0 => {
                let word = self.word();
                ir.literal(&word)
            }
            1 => ir.set(&[('a', 'b')]),
            2 => ir.set(&[(' ', ' '), ('a', 'a')]),
            3 => {
                let a = self.child(ir, depth - 1);
                let b = self.child(ir, depth - 1);
                ir.seq(&[a, b])
            }
            4 => {
                let a = self.child(ir, depth - 1);
                let b = self.child(ir, depth - 1);
                ir.choice(&[a, b])
            }
            5 => {
                let a = self.child(ir, depth - 1);
                let min = self.below(2) as u32;
                let max = (self.below(2) == 0).then(|| min + self.below(3) as u32);
                ir.repeat(a, min, max)
            }
            _ => {
                let a = self.child(ir, depth - 1);
                let test = ir.position(PositionKind::WordBoundary);
                if self.below(2) == 0 {
                    ir.seq(&[test, a])
                } else {
                    ir.seq(&[a, test])
                }
            }
        }
    }

    /// A block, alone or with a step on one side or both.
    fn pattern(&mut self) -> Pattern {
        let extent = [
            Extent::WholeText,
            Extent::AtStart,
            Extent::Search,
            EACH_LINE,
        ][self.below(4) as usize];
        let mut p = pattern(extent, |ir| {
            let before = (self.below(4) == 0).then(|| ir.literal("a"));
            let child = self.child(ir, 3);
            let words: Vec<String> = (0..1 + self.below(3)).map(|_| self.word()).collect();
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            let excluded = list(ir, &words);
            let block = ir.except(child, excluded);
            let after = (self.below(4) == 0).then(|| ir.literal("b"));
            let steps: Vec<NodeId> = [before, Some(block), after].into_iter().flatten().collect();
            ir.seq(&steps)
        });
        // No captures, so the answers do not depend on the check.
        p.policies.ambiguity = AmbiguityPolicy::Report;
        p
    }
}

/// Compare `find`, `is_match` and, where no match can be empty, `find_all`
/// with the oracle. Returns how many texts matched.
fn agrees(p: &Pattern, checked: &CheckedPattern, texts: &[String]) -> usize {
    let mut matched = 0;
    for text in texts {
        let chars: Vec<char> = text.chars().collect();
        let want = expected(p, &chars);
        // The alphabet is ASCII, so bytes are characters.
        let got = checked.find(text).expect("within budget");
        assert_eq!(
            got.as_ref().map(|m| (m.span.start, m.span.end)),
            want,
            "{text:?} {p:?}"
        );
        assert_eq!(checked.is_match(text), Ok(want.is_some()), "{text:?} {p:?}");
        matched += usize::from(want.is_some());
        let oracle = Oracle {
            pattern: p,
            text: &chars,
        };
        let empty = (0..=chars.len()).any(|at| oracle.ends(p.root, at).contains(&at));
        if p.extent == Extent::Search && !empty {
            let mut all = Vec::new();
            let mut at = 0;
            while at <= chars.len() {
                match oracle.ends(p.root, at).last() {
                    Some(&end) => {
                        all.push(at..end);
                        at = end;
                    }
                    None => at += 1,
                }
            }
            let found = checked.find_all(text).expect("within budget");
            let found: Vec<_> = found.into_iter().map(|m| m.span).collect();
            assert_eq!(found, all, "{text:?} {p:?}");
        }
    }
    matched
}

#[test]
fn the_product_matches_exactly_the_child_minus_the_excluded() {
    let texts = strings(&['a', 'b', ' ', '\n'], 5);
    let mut draw = Draw(20261228);
    let (mut patterns, mut matched) = (0, 0);
    while patterns < 250 {
        let p = draw.pattern();
        let checked = compiled(&p);
        matched += agrees(&p, &checked, &texts);
        patterns += 1;
    }
    // The comparison is not vacuous.
    assert!(matched > 10_000, "{matched}");
}

/// The oracle notices a product that forgets to take the words away.
#[test]
fn negative_control_the_oracle_catches_a_missing_exclusion() {
    let with = pattern(Extent::Search, |ir| letters_except(ir, &["ab"]));
    let without = pattern(Extent::Search, |ir| some(ir, LOWER));
    let wrong = compiled(&without);
    let caught = strings(&['a', 'b'], 3).iter().any(|text| {
        let chars: Vec<char> = text.chars().collect();
        let got = wrong
            .find(text)
            .unwrap()
            .map(|m| (m.span.start, m.span.end));
        got != expected(&with, &chars)
    });
    assert!(caught);
}

// --- Regressions from review ----------------------------------------------

/// A block under `{0,0}` is written nowhere, but it is still built. Its price
/// is held to the budgets for the whole pattern, whatever its parents multiply
/// it by.
#[test]
fn blocks_that_are_never_written_still_share_one_budget() {
    let unwritten = |blocks: usize| {
        pattern(Extent::WholeText, |ir| {
            let steps: Vec<NodeId> = (0..blocks)
                .map(|_| {
                    let a = ir.literal("a");
                    let long = ir.repeat(a, 100, Some(100));
                    let q = ir.literal("q");
                    let block = ir.except(long, q);
                    ir.repeat(block, 0, Some(0))
                })
                .collect();
            ir.seq(&steps)
        })
    };
    // One block is priced at 2 * 100 * 3 + 2 = 602 instructions.
    let limits = |max_instructions, max_compile_steps| Limits {
        max_instructions,
        max_compile_steps,
        ..Limits::default()
    };
    let plenty = 1 << 20;
    assert_eq!(id_with(&unwritten(2), limits(1204, plenty)), "accepted");
    assert_eq!(id_with(&unwritten(2), limits(1203, plenty)), "SFX-LIM-004");
    assert_eq!(id_with(&unwritten(8), limits(1204, plenty)), "SFX-LIM-004");
    assert_eq!(id_with(&unwritten(8), limits(plenty, 2000)), "SFX-LIM-004");
}

/// The copy of a block that is tried alone must renumber the block's children.
#[test]
fn a_step_before_the_block_does_not_change_the_trial() {
    let with = |extent, excluded: &str| {
        pattern(extent, |ir| {
            let x = ir.literal("x");
            let maybe = ir.repeat(x, 0, Some(1));
            let block = letters_except(ir, &[excluded]);
            ir.seq(&[maybe, block])
        })
    };
    assert_eq!(traps(&with(Extent::Search, "123")), []);
    let found = traps(&with(Extent::AtStart, "foo"));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].returned, Ok(0..2));
    assert_eq!(found[0].path, vec![1]);
}

/// What surrounds a block is not seen by the check of its sides, so their
/// position tests are taken to pass; what only they keep apart is not
/// decided.
#[test]
fn a_position_test_inside_a_block_does_not_hide_an_overlap() {
    let guarded = |block: bool| {
        pattern(Extent::Search, |ir| {
            let x = ir.literal("x");
            let inside = ir.position(PositionKind::NotWordBoundary);
            let a = ir.literal("a");
            let tested = ir.seq(&[inside, a]);
            let bare = ir.literal("a");
            let mut choice = ir.choice(&[tested, bare]);
            if block {
                let excluded = ir.literal("zz");
                choice = ir.except(choice, excluded);
            }
            ir.seq(&[x, choice])
        })
    };
    assert_eq!(id(&guarded(false)), "SFX-AMBIG-002");
    assert_eq!(id(&guarded(true)), "SFX-LIM-007");

    // A position test beside no overlap is no obstacle.
    let fine = pattern(Extent::Search, |ir| {
        let test = ir.position(PositionKind::WordBoundary);
        let a = ir.literal("a");
        let tested = ir.seq(&[test, a]);
        let b = ir.literal("b");
        let choice = ir.choice(&[tested, b]);
        let excluded = ir.literal("zz");
        ir.except(choice, excluded)
    });
    assert_eq!(id(&fine), "accepted");
}

/// A position test or a window beside the block is tried with it, since only
/// the VM can tell whether it closes the gap: "not a word boundary" does not.
#[test]
fn a_test_that_lets_a_part_through_does_not_hide_the_trap() {
    let inside_a_word = pattern(Extent::AtStart, |ir| {
        let block = letters_except(ir, &["foo"]);
        let test = ir.position(PositionKind::NotWordBoundary);
        ir.seq(&[block, test])
    });
    let found = compiled(&inside_a_word).find("foo").expect("within budget");
    assert_eq!(found.map(|m| m.span), Some(0..2));
    assert_eq!(traps(&inside_a_word)[0].returned, Ok(0..2));

    let before = |unwanted: &str| {
        pattern(Extent::AtStart, |ir| {
            let block = letters_except(ir, &["foo"]);
            let next = ir.literal(unwanted);
            let test = ir.context(false, true, next);
            // Through a capture, the window is still beside the block.
            let kept = ir.capture("x", block);
            ir.seq(&[kept, test])
        })
    };
    assert_eq!(traps(&before("x"))[0].returned, Ok(0..2));
    // This one closes the gap: the part is followed by the `o` it forbids.
    assert_eq!(traps(&before("o")), []);
    let found = compiled(&before("o")).find("foo").expect("within budget");
    assert_eq!(found, None);

    // A step before fixes the start, so a test after is enough.
    let end = pattern(Extent::Search, |ir| {
        let x = ir.literal("x");
        let block = letters_except(ir, &["foo"]);
        let test = ir.position(PositionKind::EndOfText);
        ir.seq(&[x, block, test])
    });
    assert_eq!(compiled(&end).find("xfoo").expect("within budget"), None);
    assert_eq!(traps(&end), []);
}

/// Each set of the child can need a table in every state. Here the instruction
/// price is small and only the class ranges are too many.
#[test]
fn the_class_ranges_of_a_block_are_priced() {
    let p = pattern(Extent::WholeText, |ir| {
        let ranges: Vec<(char, char)> = (0..1000)
            .map(|i| char::from_u32(0x1000 + 2 * i).expect("a scalar"))
            .map(|c| (c, c))
            .collect();
        let child = ir.set(&ranges);
        let excluded = ir.literal("ab");
        ir.except(child, excluded)
    });
    assert_eq!(id(&p), "accepted");
    let bytes = Limits {
        max_program_bytes: 60_000,
        ..Limits::default()
    };
    assert_eq!(id_with(&p, bytes), "SFX-LIM-004");
    let steps = Limits {
        max_compile_steps: 3_000,
        ..Limits::default()
    };
    assert_eq!(id_with(&p, steps), "SFX-LIM-004");
}

// --- Regressions from the second review -----------------------------------

/// The trial has only the excluded text. A test that rejects there may pass
/// after other text, so the trial is repeated without it and a difference is
/// reported.
#[test]
fn a_test_before_the_block_does_not_hide_a_trap() {
    // `x`, then a test, then the block.
    let after_x = |extent, window: bool| {
        pattern(extent, |ir| {
            let x = ir.literal("x");
            let test = if window {
                let x = ir.literal("x");
                ir.context(true, false, x)
            } else {
                ir.position(PositionKind::NotWordBoundary)
            };
            let block = letters_except(ir, &["foo"]);
            ir.seq(&[x, test, block])
        })
    };
    let window_only = pattern(Extent::Search, |ir| {
        let x = ir.literal("x");
        let test = ir.context(true, false, x);
        let block = letters_except(ir, &["foo"]);
        ir.seq(&[test, block])
    });
    for (p, expected) in [
        (after_x(Extent::Search, false), 0..3),
        (after_x(Extent::Search, true), 0..3),
        (window_only, 1..3),
    ] {
        let found = compiled(&p).find("xfoo").expect("within budget");
        assert_eq!(found.map(|m| m.span), Some(expected), "{p:?}");
        let found = traps(&p);
        assert_eq!(found.len(), 1, "{p:?}");
        assert_eq!(found[0].returned, Err(Untried::ContextDependent), "{p:?}");
    }
}

/// The same after the block, for a window that looks past the excluded text,
/// and for one that looks back beyond its start.
#[test]
fn a_window_that_looks_outside_the_word_does_not_hide_a_trap() {
    // A positive window after the block.
    let followed = pattern(Extent::AtStart, |ir| {
        let block = letters_except(ir, &["foo"]);
        let next = ir.literal("o;");
        let test = ir.context(false, false, next);
        ir.seq(&[block, test])
    });
    // A negated one with a position test, which the end of the trial passes.
    let not_followed = pattern(Extent::AtStart, |ir| {
        let block = letters_except(ir, &["fo"]);
        let o = ir.literal("o");
        let end = ir.position(PositionKind::WordBoundary);
        let next = ir.seq(&[o, end]);
        let test = ir.context(false, true, next);
        ir.seq(&[block, test])
    });
    // The part found starts inside the word, and the window before it reaches
    // further back than the word does.
    let later = pattern(Extent::Search, |ir| {
        let text = ir.literal("xf");
        let before = ir.context(true, false, text);
        let block = letters_except(ir, &["foo"]);
        let letter = ir.set(LOWER);
        let after = ir.context(false, true, letter);
        ir.seq(&[before, block, after])
    });
    for (p, text, expected) in [
        (followed, "foo;", 0..2),
        (not_followed, "fo1", 0..1),
        (later, "xfoo", 2..4),
    ] {
        let found = compiled(&p).find(text).expect("within budget");
        assert_eq!(found.map(|m| m.span), Some(expected), "{p:?}");
        let found = traps(&p);
        assert_eq!(found.len(), 1, "{p:?}");
        assert_eq!(found[0].returned, Err(Untried::ContextDependent), "{p:?}");
    }
}

/// The trial is a copy with its own numbering: a window's child moves when a
/// node before it is left out.
#[test]
fn a_window_in_a_trial_is_renumbered() {
    let p = pattern(Extent::AtStart, |ir| {
        // Consumes, so it is not part of the trial.
        let first = ir.literal("zzz");
        let block = letters_except(ir, &["foo"]);
        let next = ir.literal("x");
        let test = ir.context(false, true, next);
        ir.seq(&[first, block, test])
    });
    let found = traps(&p);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].returned, Ok(0..2));
}

/// The trials of one call share one budget for what they copy.
#[test]
fn trials_share_one_budget() {
    let p = pattern(Extent::Search, |ir| {
        let mut steps: Vec<NodeId> = (0..200)
            .map(|_| ir.position(PositionKind::WordBoundary))
            .collect();
        let blocks: Vec<NodeId> = ('a'..='t')
            .map(|c| {
                let child = ir.literal(&c.to_string());
                let excluded = ir.literal("q");
                ir.except(child, excluded)
            })
            .collect();
        steps.push(ir.choice(&blocks));
        ir.seq(&steps)
    });
    // No block can find a part of `q`, and with room that is shown.
    assert_eq!(traps(&p), []);
    let limits = Limits {
        max_compile_steps: 2_000,
        ..Limits::default()
    };
    let found = except_prefix_traps(&p, limits).expect("compiles");
    assert!(!found.is_empty() && found.len() < 20, "{}", found.len());
    assert!(found
        .iter()
        .all(|trap| trap.returned == Err(Untried::OutOfBudget)));
}

/// The block alone can cost more to check than the whole pattern, which stops
/// at a step that can never match. The trial is then refused, and says so.
#[test]
fn a_trial_that_does_not_compile_is_reported() {
    let p = pattern(Extent::AtStart, |ir| {
        let a = ir.literal("a");
        let same = ir.literal("a");
        let never = ir.except(a, same);
        let set = ir.set(LOWER);
        let child = ir.repeat(set, 1, Some(40));
        let excluded = ir.literal(&"q".repeat(30));
        let block = ir.except(child, excluded);
        ir.seq(&[never, block])
    });
    let limits = Limits {
        max_ambiguity_check_steps: 4_000,
        ..Limits::default()
    };
    let found = except_prefix_traps(&p, limits).expect("the whole compiles");
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].returned,
        Err(Untried::Refused(DiagnosticId::AmbiguityCheckLimit))
    );
}

// --- Regressions from the third review ------------------------------------

/// With nothing before the block in a search, the second trial searches too:
/// the part that shows the trap may begin later in the word.
#[test]
fn the_second_trial_looks_for_a_later_start() {
    let listed = pattern(Extent::Search, |ir| {
        let child = list(ir, &["foo", "oo"]);
        let excluded = ir.literal("foo");
        let block = ir.except(child, excluded);
        let next = ir.literal(";");
        let test = ir.context(false, false, next);
        ir.seq(&[block, test])
    });
    let bounded = pattern(Extent::Search, |ir| {
        let block = letters_except(ir, &["foo"]);
        let boundary = ir.position(PositionKind::WordBoundary);
        let next = ir.literal(";");
        let test = ir.context(false, false, next);
        ir.seq(&[block, boundary, test])
    });
    for p in [listed, bounded] {
        let found = compiled(&p).find("foo;").expect("within budget");
        assert_eq!(found.map(|m| m.span), Some(1..3), "{p:?}");
        let found = traps(&p);
        assert_eq!(found.len(), 1, "{p:?}");
        assert_eq!(found[0].returned, Err(Untried::ContextDependent), "{p:?}");
    }
}

/// A block held in place costs nothing and is never reported, however many
/// there are: what surrounds each is worked out once for its sequence.
#[test]
fn many_held_blocks_are_not_reported() {
    let p = pattern(Extent::Search, |ir| {
        let mut steps = vec![ir.literal(";")];
        for _ in 0..1000 {
            let child = ir.literal("a");
            let excluded = ir.literal("q");
            steps.push(ir.except(child, excluded));
            steps.push(ir.literal(";"));
        }
        ir.seq(&steps)
    });
    assert_eq!(traps(&p), []);
}

/// Many blocks behind many tests would each copy all of them: the budget for
/// the call stops that, and says so.
#[test]
fn many_blocks_behind_many_tests_run_out_of_budget() {
    let p = pattern(Extent::Search, |ir| {
        let mut steps: Vec<NodeId> = (0..12_000)
            .map(|_| ir.position(PositionKind::WordBoundary))
            .collect();
        let blocks: Vec<NodeId> = (0..1_300)
            .map(|i| {
                let c = char::from_u32(0x100 + i).expect("a scalar");
                let child = ir.literal(&c.to_string());
                let excluded = ir.literal("q");
                ir.except(child, excluded)
            })
            .collect();
        steps.push(ir.choice(&blocks));
        ir.seq(&steps)
    });
    let found = traps(&p);
    // At most a few dozen blocks fit; the rest are not analysed.
    assert!(found.len() > 1_250, "{}", found.len());
    assert!(found
        .iter()
        .all(|trap| trap.returned == Err(Untried::OutOfBudget)));
}

/// What holds a sequence's step holds whatever is nested in that step.
#[test]
fn a_held_block_nested_below_the_sequence_is_not_a_trap() {
    let p = pattern(Extent::Search, |ir| {
        let open = ir.literal(";");
        let block = letters_except(ir, &["foo"]);
        let digit = ir.literal("1");
        let either = ir.choice(&[block, digit]);
        let close = ir.literal(";");
        ir.seq(&[open, either, close])
    });
    assert_eq!(traps(&p), []);
}
