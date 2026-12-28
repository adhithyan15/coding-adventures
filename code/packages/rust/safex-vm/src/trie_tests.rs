//! # The trie changes no result
//!
//! Every case is compiled twice, with the literal branches of each choice
//! shared and not, and every operation must answer the same: spans and
//! captures included. The shared program is also compared with the exhaustive
//! oracle, and a trie that is wrong on purpose must be caught.

use crate::ir::{AmbiguityPolicy, LineFamily, MatchPolicy, NodeKind};
use crate::support::generate::Gen;
use crate::support::oracle::{all_matches, Policy};
use crate::trie::Sharing;
use crate::{CheckedPattern, Extent, Ir, Limits, NodeId, Pattern, TemplatePart};
use coding_adventures_test_bootstrap::prng::SplitMix64;

const SEED: u64 = 0x5AFE_2100_0007;
const CASES: u64 = 20_000;

/// Compile both ways, as SafeX does or, if refused as ambiguous, without
/// captures under `ambiguity: report`.
fn both(mut pattern: Pattern, sharing: Sharing) -> (Pattern, CheckedPattern, CheckedPattern) {
    let limits = Limits::default();
    if let Err(e) = CheckedPattern::compile(&pattern, limits) {
        assert!(
            e.id.as_str().starts_with("SFX-AMBIG-"),
            "{e}: {:?}",
            pattern.nodes
        );
        for node in &mut pattern.nodes {
            if let NodeKind::Capture { child, .. } = node.kind {
                node.kind = NodeKind::Seq(vec![child]);
            }
        }
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
    }
    let build =
        |sharing| CheckedPattern::compile_sharing(&pattern, limits, sharing).expect("compiles");
    let (shared, plain) = (build(sharing), build(Sharing::Off));
    (pattern, shared, plain)
}

fn results(checked: &CheckedPattern, text: &str) -> String {
    let found = checked.find(text).expect("find");
    let matched = checked.is_match(text).expect("is_match");
    if !checked
        .allowed_operations()
        .allows(crate::Operation::FindAll)
    {
        return format!("{matched} {found:?}");
    }
    let mut template = vec![TemplatePart::Literal("<".into())];
    for name in checked.capture_names() {
        template.push(TemplatePart::Capture(name.clone()));
    }
    format!(
        "{matched} {found:?} {:?} {:?} {:?}",
        checked.find_all(text).expect("find_all"),
        checked.split(text).expect("split"),
        checked.replace(text, &template).expect("replace")
    )
}

/// A keyword-list pattern from the brute-force generator and a few short
/// inputs over its letters.
fn case(index: u64) -> (Pattern, Vec<String>) {
    let mut g = Gen::small(SEED.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15)));
    let pattern = g.keyword_pattern();
    let alphabet = g.alphabet();
    let mut rng = SplitMix64::new(SEED ^ index);
    let texts = (0..3)
        .map(|_| {
            (0..rng.bounded(14))
                .map(|_| alphabet[rng.bounded(alphabet.len() as u64) as usize])
                .collect()
        })
        .collect();
    (pattern, texts)
}

/// Bigger lists: words over a few letters (and a two-byte one), so that nodes
/// have several children and words end inside other words.
fn big_case(index: u64) -> (Pattern, Vec<String>) {
    list_case(index, None)
}

/// Lists whose words all have one length, `1 + index % 4` letters, so that no
/// word is a prefix of another: the lists `leftmost-first` may share.
fn same_length_case(index: u64) -> (Pattern, Vec<String>) {
    list_case(index, Some(1 + index % 4))
}

fn list_case(index: u64, length: Option<u64>) -> (Pattern, Vec<String>) {
    const LETTERS: [char; 5] = ['a', 'b', 'c', 'd', '\u{e9}'];
    let mut rng = SplitMix64::new(SEED.wrapping_mul(3) ^ index.wrapping_mul(0x9E37_79B9));
    let mut word = |longest: u64| -> String {
        (0..1 + rng.bounded(longest))
            .map(|_| LETTERS[rng.bounded(LETTERS.len() as u64) as usize])
            .collect()
    };
    let mut ir = Ir::new();
    let count = 2 + index % 40;
    let branches: Vec<NodeId> = (0..count)
        .map(|_| {
            let text = match length {
                Some(n) => (0..n).map(|_| word(1)).collect(),
                None => word(6),
            };
            ir.literal(&text)
        })
        .collect();
    let list = ir.choice(&branches);
    let root = match index % 4 {
        0 => list,
        1 => {
            let list = ir.capture("x", list);
            let tail = ir.literal(";");
            ir.seq(&[list, tail])
        }
        2 => ir.repeat(list, 1, Some(3)),
        _ => {
            // Literal branches beside one that is not.
            let digit = ir.set(&[('0', '9')]);
            let digit = ir.capture("d", digit);
            let either = ir.choice(&[list, digit]);
            let tail = ir.literal(";");
            ir.seq(&[either, tail])
        }
    };
    let extent = match index % 7 {
        0 => Extent::WholeText,
        1 => Extent::AtStart,
        2 => Extent::EachLine(LineFamily::Safex),
        _ => Extent::Search,
    };
    let texts = (0..3)
        .map(|_| {
            let mut text = String::new();
            for _ in 0..word(9).chars().count() {
                text.push_str(&word(5));
                text.push_str(["", "", ";", "0", "\n"][word(5).len() % 5]);
            }
            text
        })
        .collect();
    (ir.finish(root, extent), texts)
}

#[test]
fn the_trie_changes_no_result() {
    let (mut compared, mut smaller) = (0_u64, 0_u64);
    for index in 0..CASES {
        for (kind, (pattern, texts)) in [("small", case(index)), ("big", big_case(index))] {
            let (pattern, shared, plain) = both(pattern, Sharing::Trie);
            assert!(
                shared.weighted_size() <= plain.weighted_size(),
                "{kind} {index}: {:?}",
                pattern.nodes
            );
            smaller += u64::from(shared.weighted_size() < plain.weighted_size());
            for text in texts {
                compared += 1;
                assert_eq!(
                    results(&shared, &text),
                    results(&plain, &text),
                    "seed {SEED:#x} {kind} {index}: {text:?}\n{:?}",
                    pattern.nodes
                );
            }
        }
    }
    println!("trie: {compared} inputs compared, {smaller} programs made smaller");
    assert!(smaller > CASES, "{smaller}");
}

#[test]
fn the_shared_program_agrees_with_the_oracle() {
    let mut matched = 0_u64;
    for index in 0..CASES {
        let (pattern, texts) = case(index);
        let (pattern, shared, _) = both(pattern, Sharing::Trie);
        for text in texts {
            let expected = all_matches(&pattern, &text, Policy::LeftmostLongest);
            let found = shared.find(&text).expect("find");
            assert_eq!(
                found.as_ref().map(|m| (m.span.start, m.span.end)),
                expected.first().map(|w| (w.start, w.end)),
                "{index}: {text:?}"
            );
            if let (Some(m), Some(w)) = (found, expected.first()) {
                let caps: Vec<_> = m
                    .captures
                    .iter()
                    .map(|c| c.as_ref().map(|r| (r.start, r.end)))
                    .collect();
                assert!(w.captures.contains(&caps), "{index}: {text:?}");
                matched += 1;
            }
        }
    }
    assert!(matched > CASES / 2, "{matched}");
}

#[test]
fn negative_control_a_wrong_trie_is_caught() {
    let mut caught = 0_u64;
    for index in 0..2_000 {
        let (pattern, texts) = big_case(index);
        let (_, broken, plain) = both(pattern, Sharing::ForgetPrefixWords);
        caught += u64::from(
            texts
                .iter()
                .any(|t| results(&broken, t) != results(&plain, t)),
        );
    }
    println!("trie control: caught on {caught} of 2000 cases");
    assert!(caught > 100, "{caught}");
}

/// The numbers for the report: an unshared list costs two steps a keyword at
/// every position.
#[test]
fn steps_per_character_before_and_after() {
    let mut rng = SplitMix64::new(SEED);
    let mut ir = Ir::new();
    let branches: Vec<NodeId> = (0..5_000)
        .map(|_| {
            let word: String = (0..3 + rng.bounded(10))
                .map(|_| char::from(b'a' + rng.bounded(26) as u8))
                .collect();
            ir.literal(&word)
        })
        .collect();
    let root = ir.choice(&branches);
    let mut pattern = ir.finish(root, Extent::Search);
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    // No keyword is all capitals: both programs read all of it.
    let text = "X".repeat(2_000);
    let per_char = |sharing| {
        let checked = CheckedPattern::compile_sharing(&pattern, Limits::default(), sharing)
            .expect("compiles");
        let (found, usage) = checked.find_with_usage(&text).expect("within budget");
        assert_eq!(found, None);
        usage.steps / text.len() as u64
    };
    let (before, after) = (per_char(Sharing::Off), per_char(Sharing::Trie));
    println!("5000 keywords, steps per character on no match: {before} unshared, {after} shared");
    assert!(before > 9_000 && after < 100, "{before} {after}");
}

/// The same pattern under `leftmost-first`, where the order of the branches is
/// the result.
fn leftmost_first((mut pattern, texts): (Pattern, Vec<String>)) -> (Pattern, Vec<String>) {
    // As the regex front end sets them: leftmost-first needs `report`.
    pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    (pattern, texts)
}

/// Under `leftmost-first` only order-free choices are shared, and sharing them
/// changes no result. The same-length lists make sure that sharing happens.
#[test]
fn under_leftmost_first_the_trie_changes_no_result() {
    let (mut compared, mut smaller) = (0_u64, 0_u64);
    for index in 0..CASES / 4 {
        for (kind, case) in [
            ("small", case(index)),
            ("big", big_case(index)),
            ("same length", same_length_case(index)),
        ] {
            let (pattern, texts) = leftmost_first(case);
            let (pattern, shared, plain) = both(pattern, Sharing::Trie);
            assert!(shared.weighted_size() <= plain.weighted_size());
            smaller += u64::from(shared.weighted_size() < plain.weighted_size());
            for text in texts {
                compared += 1;
                assert_eq!(
                    results(&shared, &text),
                    results(&plain, &text),
                    "seed {SEED:#x} leftmost-first {kind} {index}: {text:?}\n{:?}",
                    pattern.nodes
                );
            }
        }
    }
    println!("trie, leftmost-first: {compared} inputs compared, {smaller} programs made smaller");
    assert!(smaller > CASES / 8, "{smaller}");
}

#[test]
fn under_leftmost_first_the_shared_program_agrees_with_the_oracle() {
    let mut matched = 0_u64;
    for index in 0..CASES / 4 {
        for (pattern, texts) in [case(index), same_length_case(index)].map(leftmost_first) {
            let (pattern, shared, _) = both(pattern, Sharing::Trie);
            for text in texts {
                let expected = all_matches(&pattern, &text, Policy::LeftmostFirst);
                let found = shared.find(&text).expect("find");
                assert_eq!(
                    found.as_ref().map(|m| (m.span.start, m.span.end)),
                    expected.first().map(|w| (w.start, w.end)),
                    "{index}: {text:?}\n{:?}",
                    pattern.nodes
                );
                matched += u64::from(found.is_some());
            }
        }
    }
    assert!(matched > CASES / 8, "{matched}");
}

/// The control: sharing every list under `leftmost-first`, prefixes and other
/// branches included, must be caught by the comparison above.
#[test]
fn negative_control_sharing_regardless_of_order_is_caught() {
    let mut caught = 0_u64;
    for index in 0..2_000 {
        let (pattern, texts) = leftmost_first(big_case(index));
        let (_, broken, plain) = both(pattern, Sharing::IgnoreOrder);
        caught += u64::from(
            texts
                .iter()
                .any(|t| results(&broken, t) != results(&plain, t)),
        );
    }
    println!("leftmost-first trie control: caught on {caught} of 2000 cases");
    assert!(caught > 100, "{caught}");
}

/// The H1 benchmark's keyword list, as the regex front end gives it: under
/// `leftmost-first`, one switch a position instead of two steps a keyword.
#[test]
fn a_leftmost_first_keyword_list_is_shared() {
    let mut ir = Ir::new();
    let branches: Vec<NodeId> = ["Sherlock", "Holmes", "Watson", "Irene", "Adler"]
        .iter()
        .map(|w| ir.literal(w))
        .collect();
    let root = ir.choice(&branches);
    let mut pattern = ir.finish(root, Extent::Search);
    pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    let text = "x".repeat(1_000);
    let per_char = |sharing| {
        let checked = CheckedPattern::compile_sharing(&pattern, Limits::default(), sharing)
            .expect("compiles");
        let (found, usage) = checked.find_with_usage(&text).expect("within budget");
        assert_eq!(found, None);
        usage.steps / text.len() as u64
    };
    let (before, after) = (per_char(Sharing::Off), per_char(Sharing::Trie));
    // The search's own loop costs a few steps either way; the list cost two
    // a keyword and now costs one switch. Measured: 9 and 4.
    assert!(before >= 9 && after * 2 <= before, "{before} {after}");
}

/// Source-preserving frontends keep grouping nodes. Only a private executable
/// view may recognize their literal arms; the public arena still has every node.
fn grouped_words(words: &[&str], wrappers: usize, outer: usize, extent: Extent) -> Pattern {
    let mut ir = Ir::new();
    let arms: Vec<_> = words
        .iter()
        .map(|word| {
            let mut arm = ir.literal(word);
            for _ in 0..wrappers {
                arm = ir.seq(&[arm]);
            }
            arm
        })
        .collect();
    let mut root = ir.choice(&arms);
    for _ in 0..outer {
        root = ir.seq(&[root]);
    }
    let mut pattern = ir.finish(root, extent);
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    pattern
}

#[test]
fn singleton_literal_views_match_direct_shapes_and_every_existing_operation() {
    let groups: &[&[&str]] = &[
        &["a", "b"],
        &["ab", "ac"],
        &["ab", "a"],
        &["a", "a", "b"],
        &["é", "ø"],
        &["\0", "x"],
    ];
    for words in groups {
        for policy in [MatchPolicy::LeftmostLongest, MatchPolicy::LeftmostFirst] {
            for extent in [
                Extent::AtStart,
                Extent::WholeText,
                Extent::Search,
                Extent::EachLine(LineFamily::Safex),
            ] {
                let mut flat = grouped_words(words, 0, 0, extent);
                flat.policies.match_policy = policy;
                let direct = CheckedPattern::compile(&flat, Limits::default()).unwrap();
                for wrappers in [1, 3] {
                    let mut grouped = grouped_words(words, wrappers, 2, extent);
                    grouped.policies.match_policy = policy;
                    let (_, shared, plain) = both(grouped, Sharing::Trie);
                    assert_eq!(shared.program().insts, direct.program().insts);
                    assert_eq!(shared.program().tables, direct.program().tables);
                    for text in ["", "a", "ab", "ac", "abac", "\0", "é", "🙂é", "\ra\nb\r\n"] {
                        assert_eq!(results(&shared, text), results(&plain, text));
                        assert_eq!(results(&shared, text), results(&direct, text));
                        // Identical executable programs have identical logical
                        // Usage; the unshared program deliberately has its own.
                        assert_eq!(shared.find_with_usage(text), direct.find_with_usage(text));
                    }
                }
            }
        }
    }
}

#[test]
fn singleton_view_prices_have_explicit_new_and_unchanged_legacy_boundaries() {
    use crate::DiagnosticId;
    let mut grouped = grouped_words(&["a", "b"], 1, 2, Extent::AtStart);
    grouped.policies.match_policy = MatchPolicy::LeftmostFirst;
    assert_eq!(grouped.nodes.len(), 7);
    let limits = |steps| Limits {
        max_compile_steps: steps,
        ..Limits::default()
    };
    CheckedPattern::compile(&grouped, limits(57)).unwrap();
    let refused = CheckedPattern::compile(&grouped, limits(56)).unwrap_err();
    assert_eq!(refused.id, DiagnosticId::CompileLimit);
    assert!(refused.path.is_empty());
    assert_eq!(refused.span, None);
    CheckedPattern::compile_sharing(&grouped, limits(9), Sharing::Off).unwrap();
    assert_eq!(
        CheckedPattern::compile_sharing(&grouped, limits(8), Sharing::Off)
            .unwrap_err()
            .id,
        DiagnosticId::CompileLimit
    );
    let mut direct = grouped_words(&["a", "b"], 0, 0, Extent::AtStart);
    direct.policies.match_policy = MatchPolicy::LeftmostFirst;
    CheckedPattern::compile(&direct, limits(13)).unwrap();
    assert_eq!(
        CheckedPattern::compile(&direct, limits(12)).unwrap_err().id,
        DiagnosticId::CompileLimit
    );
}

#[test]
fn singleton_views_preserve_original_tree_depth_and_source_diagnostics() {
    use crate::ir::{CaseMode, Span};
    use crate::DiagnosticId;
    let pattern = grouped_words(&["a", "b"], 1, 2, Extent::AtStart);
    for limits in [
        Limits {
            max_ast_nodes: 6,
            ..Limits::default()
        },
        Limits {
            max_nesting_depth: 4,
            ..Limits::default()
        },
    ] {
        assert_eq!(
            CheckedPattern::compile(&pattern, limits).unwrap_err().id,
            DiagnosticId::ParseLimit
        );
    }
    let mut empty_literal = pattern.clone();
    let NodeKind::Literal { text, .. } = &mut empty_literal.nodes[0].kind else {
        panic!("authored first literal")
    };
    text.clear();
    assert_eq!(
        CheckedPattern::compile(&empty_literal, Limits::default())
            .unwrap_err()
            .id,
        DiagnosticId::MalformedIr
    );
    let mut malformed = pattern.clone();
    malformed.nodes[4].kind = NodeKind::Choice(vec![NodeId(1), NodeId(1)]);
    assert_eq!(
        CheckedPattern::compile(&malformed, Limits::default())
            .unwrap_err()
            .id,
        DiagnosticId::MalformedIr
    );
    let mut unsupported = pattern;
    unsupported.nodes[2].span = Span { start: 7, end: 10 };
    let NodeKind::Literal { case, .. } = &mut unsupported.nodes[2].kind else {
        panic!("authored second literal")
    };
    *case = CaseMode::AsciiFold;
    let error = CheckedPattern::compile(
        &unsupported,
        Limits {
            max_compile_steps: 56,
            ..Limits::default()
        },
    )
    .unwrap_err();
    assert_eq!(error.id, DiagnosticId::NotSupportedInM1);
    assert_eq!(error.path, vec![0, 0, 1, 0]);
    assert_eq!(error.span, Some(Span { start: 7, end: 10 }));
}

#[test]
fn singleton_views_do_not_cross_opaque_nodes() {
    use crate::ir::PositionKind;
    for kind in 0..6 {
        let mut ir = Ir::new();
        let opaque = match kind {
            0 => ir.seq(&[]),
            1 => {
                let a = ir.literal("a");
                let b = ir.literal("b");
                ir.seq(&[a, b])
            }
            2 => {
                let a = ir.literal("a");
                ir.repeat(a, 1, Some(1))
            }
            3 => {
                let a = ir.literal("a");
                ir.capture("picked", a)
            }
            4 => ir.position(PositionKind::StartOfText),
            _ => {
                let a = ir.literal("a");
                ir.context(false, false, a)
            }
        };
        let left = ir.seq(&[opaque]);
        let z = ir.literal("z");
        let right = ir.seq(&[z]);
        let root = ir.choice(&[left, right]);
        let pattern = ir.finish(root, Extent::Search);
        let (_, shared, plain) = both(pattern, Sharing::Trie);
        assert!(shared
            .program()
            .insts
            .iter()
            .all(|inst| !matches!(inst, crate::program::Inst::Switch(_))));
        if kind == 3 {
            assert_eq!(shared.capture_names().len(), 1);
            assert_eq!(
                shared.find("a").unwrap().unwrap().captures,
                vec![Some(0..1)]
            );
        }
        for text in ["", "a", "ab", "z", "az", "🙂z"] {
            assert_eq!(results(&shared, text), results(&plain, text));
        }
    }
}

#[test]
fn singleton_choices_inside_a_window_keep_the_original_program() {
    for behind in [false, true] {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let a = ir.seq(&[a]);
        let b = ir.literal("b");
        let b = ir.seq(&[b]);
        let choice = ir.choice(&[a, b]);
        let root = ir.context(behind, false, choice);
        let pattern = ir.finish(root, Extent::Search);
        let (_, shared, plain) = both(pattern, Sharing::Trie);
        assert_eq!(shared.program().insts, plain.program().insts);
        assert!(shared
            .program()
            .insts
            .iter()
            .all(|inst| !matches!(inst, crate::program::Inst::Switch(_))));
        for text in ["", "a", "b", "x", "ab", "🙂a"] {
            assert_eq!(results(&shared, text), results(&plain, text));
        }
    }
}

#[test]
fn singleton_wrapped_words_expose_the_owned_wrong_order_control() {
    let mut pattern = grouped_words(&["ab", "a"], 2, 1, Extent::AtStart);
    pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    let (_, broken, plain) = both(pattern, Sharing::IgnoreOrder);
    assert_ne!(results(&broken, "ab"), results(&plain, "ab"));
}

#[test]
fn singleton_views_price_mixed_direct_and_multibyte_words_without_double_charging() {
    use crate::DiagnosticId;
    let mut ir = Ir::new();
    let e = ir.literal("é");
    let x = ir.literal("x");
    let abc = ir.literal("abc");
    let abc = ir.seq(&[abc]);
    let abc = ir.seq(&[abc]);
    let choice = ir.choice(&[e, x, abc]);
    let root = ir.seq(&[choice]);
    let mut pattern = ir.finish(root, Extent::AtStart);
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    // Seven nodes plus five literal scalars give W=12. The direct é/x
    // construction price 9 is retained once; expanded construction is 15.
    // A=28, R=E=3: 12+9+28+6+3+(15-9)=64, rather than 73.
    CheckedPattern::compile(
        &pattern,
        Limits {
            max_compile_steps: 64,
            ..Limits::default()
        },
    )
    .unwrap();
    assert_eq!(
        CheckedPattern::compile(
            &pattern,
            Limits {
                max_compile_steps: 63,
                ..Limits::default()
            }
        )
        .unwrap_err()
        .id,
        DiagnosticId::CompileLimit
    );
}

#[test]
fn singleton_views_keep_prefix_priority_with_a_continuation() {
    let mut ir = Ir::new();
    let ab = ir.literal("ab");
    let ab = ir.seq(&[ab]);
    let a = ir.literal("a");
    let a = ir.seq(&[a]);
    let choice = ir.choice(&[ab, a]);
    let b = ir.literal("b");
    let root = ir.seq(&[choice, b]);
    let mut pattern = ir.finish(root, Extent::AtStart);
    pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    let (_, shared, plain) = both(pattern.clone(), Sharing::Trie);
    assert_eq!(shared.program().insts, plain.program().insts);
    assert_eq!(shared.find("abb").unwrap().unwrap().span, 0..3);
    let (_, broken, _) = both(pattern, Sharing::IgnoreOrder);
    assert_ne!(results(&broken, "abb"), results(&plain, "abb"));
}

#[test]
fn singleton_views_retain_captures_and_the_owned_cross_capture_fault_loses_them() {
    let mut ir = Ir::new();
    let a = ir.literal("a");
    let a = ir.capture("picked", a);
    let a = ir.seq(&[a]);
    let b = ir.literal("b");
    let b = ir.seq(&[b]);
    let root = ir.choice(&[a, b]);
    let pattern = ir.finish(root, Extent::Search);
    let (_, shared, plain) = both(pattern.clone(), Sharing::Trie);
    assert_eq!(shared.capture_names().len(), 1);
    assert_eq!(
        shared.find("a").unwrap().unwrap().captures,
        vec![Some(0..1)]
    );
    assert_eq!(results(&shared, "a"), results(&plain, "a"));
    let (_, broken, _) = both(pattern, Sharing::CrossCapture);
    assert_ne!(results(&broken, "a"), results(&plain, "a"));
}

#[test]
fn singleton_views_price_emitted_repeats_and_unemitted_arms_conservatively() {
    use crate::DiagnosticId;
    for (min, max, price) in [
        (0, Some(0), 41),
        (2, Some(2), 65),
        (0, None, 53),
        (2, None, 77),
    ] {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let a = ir.seq(&[a]);
        let b = ir.literal("b");
        let b = ir.seq(&[b]);
        let choice = ir.choice(&[a, b]);
        let root = ir.repeat(choice, min, max);
        let mut pattern = ir.finish(root, Extent::Search);
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
        assert_eq!(pattern.nodes.len(), 6);
        // A=24, 2R=8 and delta=8. Root work is 1/17/9/25;
        // copied view E is 0/8/4/12. Even {0,0} keeps the probe price.
        CheckedPattern::compile(
            &pattern,
            Limits {
                max_compile_steps: price,
                ..Limits::default()
            },
        )
        .unwrap();
        assert_eq!(
            CheckedPattern::compile(
                &pattern,
                Limits {
                    max_compile_steps: price - 1,
                    ..Limits::default()
                }
            )
            .unwrap_err()
            .id,
            DiagnosticId::CompileLimit
        );
        let (_, shared, plain) = both(pattern, Sharing::Trie);
        for text in ["", "a", "ab", "aba", "x", "abxab"] {
            assert_eq!(results(&shared, text), results(&plain, text));
        }
    }
}

#[test]
fn singleton_probe_prices_stop_at_opaque_terminals() {
    use crate::DiagnosticId;
    for depth in [0, 4, 32] {
        for (kind, base_work, base_price) in
            [(0, 9, 45), (1, 8, 44), (2, 8, 44), (3, 8, 44), (4, 10, 50)]
        {
            let mut ir = Ir::new();
            let mut content = ir.literal("a");
            // These original nodes must still be admitted and emitted, but
            // a view must never inspect them below an opaque terminal.
            for _ in 0..depth {
                content = ir.repeat(content, 1, Some(1));
            }
            let opaque = match kind {
                0 => ir.repeat(content, 1, Some(1)),
                1 => ir.choice(&[content]),
                2 => ir.capture("picked", content),
                3 => ir.context(false, false, content),
                _ => {
                    let x = ir.literal("x");
                    ir.seq(&[content, x])
                }
            };
            let left = ir.seq(&[opaque]);
            let z = ir.literal("z");
            let right = ir.seq(&[z]);
            let root = ir.choice(&[left, right]);
            let mut pattern = ir.finish(root, Extent::AtStart);
            pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
            pattern.policies.ambiguity = AmbiguityPolicy::Report;
            // Both root probes visit exactly two nodes, including the opaque
            // endpoint: R=E=4. No trie has two words, so Told=Tnew=0.
            // Each deeper Repeat adds one original node and two work units;
            // it adds 4 to A, but adds nothing to R or E.
            let price = base_price + 6 * depth;
            let limits = |steps| Limits {
                max_compile_steps: steps,
                ..Limits::default()
            };
            // B is the original IR-validation subtotal, not a promise that
            // every subsequent program-validation stage fits that allowance.
            crate::validate::validate_with_view(
                &pattern,
                &limits(base_work + 2 * depth),
                crate::trie::LiteralView::Direct,
            )
            .unwrap();
            assert_eq!(
                crate::validate::validate_with_view(
                    &pattern,
                    &limits(base_work + 2 * depth - 1),
                    crate::trie::LiteralView::Direct,
                )
                .unwrap_err()
                .id,
                DiagnosticId::CompileLimit
            );
            let shared = CheckedPattern::compile(&pattern, limits(price)).unwrap();
            let error = CheckedPattern::compile(&pattern, limits(price - 1)).unwrap_err();
            assert_eq!(error.id, DiagnosticId::CompileLimit);
            assert!(error.path.is_empty());
            assert_eq!(error.span, None);
            let plain =
                CheckedPattern::compile_sharing(&pattern, limits(price), Sharing::Off).unwrap();
            assert_eq!(shared.program().insts, plain.program().insts);
            for text in ["", "a", "ax", "z", "az"] {
                assert_eq!(results(&shared, text), results(&plain, text));
            }
        }
    }
}
