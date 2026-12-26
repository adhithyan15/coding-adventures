//! # M2b: keyword lists compile under the default budgets
//!
//! A `one of` list is a choice of literals. Comparing every pair of its
//! branches costs the square of its length, which refused a list of 400
//! four-letter keywords as not analysed. The check now shares the keywords'
//! prefixes, so these gates hold with **default budgets**:
//!
//! | List | Result |
//! |---|---|
//! | 400 four-letter keywords | compiles |
//! | 5,000 keywords of 3 to 12 letters | compiles |
//! | either list with one keyword twice | `SFX-AMBIG-002` |
//! | a keyword that is a prefix of another | accepted (different text) |
//! | the same, between two captures that can trade a letter | `SFX-AMBIG-001` |

use coding_adventures_test_bootstrap::prng::SplitMix64;
use safex_vm::{
    AmbiguityAnalysis, CheckedPattern, CompileError, Extent, Ir, Limits, NodeId, Pattern,
};
use std::collections::BTreeSet;
use std::time::Instant;

const SEED: u64 = 0x5AFE_2100_0005;

/// `count` distinct keywords of `shortest..=longest` lower-case letters.
fn keywords(count: usize, shortest: u64, longest: u64) -> Vec<String> {
    let mut rng = SplitMix64::new(SEED);
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    while out.len() < count {
        let length = shortest + rng.bounded(longest - shortest + 1);
        let word: String = (0..length)
            .map(|_| char::from(b'a' + rng.bounded(26) as u8))
            .collect();
        if seen.insert(word.clone()) {
            out.push(word);
        }
    }
    out
}

fn one_of(ir: &mut Ir, words: &[String]) -> NodeId {
    let branches: Vec<NodeId> = words.iter().map(|w| ir.literal(w)).collect();
    ir.choice(&branches)
}

fn list(words: &[String], extent: Extent) -> Pattern {
    let mut ir = Ir::new();
    let root = one_of(&mut ir, words);
    ir.finish(root, extent)
}

fn timed(name: &str, pattern: &Pattern) -> Result<CheckedPattern, CompileError> {
    let started = Instant::now();
    let result = CheckedPattern::compile(pattern, Limits::default());
    println!(
        "KEYWORDS | {name} | {} | {} ms",
        result
            .as_ref()
            .map_or_else(|e| e.id.as_str(), |_| "compiled"),
        started.elapsed().as_millis()
    );
    result
}

/// A list compiles as unambiguous and finds its own keywords; with one
/// keyword twice it is refused, and the witness is that keyword.
fn gate(name: &str, words: &[String]) {
    for extent in [Extent::WholeText, Extent::Search] {
        let checked = timed(&format!("{name} {extent:?}"), &list(words, extent))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            checked.ambiguity_analysis(),
            &AmbiguityAnalysis::Unambiguous
        );
        for word in [&words[0], &words[words.len() / 2], &words[words.len() - 1]] {
            let found = checked.find(word).expect("within budget");
            assert_eq!(found.map(|m| m.span), Some(0..word.len()), "{word}");
        }
        assert_eq!(checked.find("0").expect("within budget"), None);
    }
    // The duplicate first, in the middle and last.
    for (place, at) in [(0, 1), (words.len() / 2, 0), (words.len() - 1, words.len())] {
        let mut twice = words.to_vec();
        twice.insert(at, words[place].clone());
        let e = timed(
            &format!("{name}, one twice"),
            &list(&twice, Extent::WholeText),
        )
        .expect_err("a duplicate is ambiguous");
        assert_eq!(e.id.as_str(), "SFX-AMBIG-002", "{name}: {e}");
        let found = e.ambiguity.expect("a witness");
        assert_eq!(found.witness, words[place]);
        // The two steps are the two copies.
        for step in &found.steps {
            assert_eq!(twice[step.path[0]], words[place]);
        }
        assert_ne!(found.steps[0].path, found.steps[1].path);
    }
}

#[test]
fn four_hundred_four_letter_keywords() {
    gate("400 keywords", &keywords(400, 4, 4));
}

#[test]
fn five_thousand_keywords_of_mixed_length() {
    gate("5000 keywords", &keywords(5_000, 3, 12));
}

/// SAFEX20 §7: branches that match different text are no error, however one
/// is a prefix of another; captures that would differ are.
#[test]
fn a_prefix_of_another_keyword_follows_the_result_rule() {
    for count in [2, 400] {
        let mut words = keywords(count, 6, 6);
        words.extend(["a".to_string(), "ab".to_string()]);
        timed("prefixes, alone", &list(&words, Extent::Search)).expect("different text");

        // (x: a | ab | ...) (y: c | bc): "abc" sets the captures two ways.
        let mut ir = Ir::new();
        let x = one_of(&mut ir, &words);
        let x = ir.capture("x", x);
        let y = one_of(&mut ir, &["c".to_string(), "bc".to_string()]);
        let y = ir.capture("y", y);
        let root = ir.seq(&[x, y]);
        let e =
            timed("prefixes, captured", &ir.finish(root, Extent::Search)).expect_err("two results");
        assert_eq!(e.id.as_str(), "SFX-AMBIG-001", "{e}");
        assert_eq!(e.ambiguity.expect("a witness").witness, "abc");

        // The same letters without captures give one result.
        let mut ir = Ir::new();
        let x = one_of(&mut ir, &words);
        let y = one_of(&mut ir, &["c".to_string(), "bc".to_string()]);
        let root = ir.seq(&[x, y]);
        timed("prefixes, uncaptured", &ir.finish(root, Extent::Search)).expect("one result");
    }
}

/// 1,000 two-character words whose first characters are all different, as a
/// CJK word list has. The trie root then has 1,000 children, and pairing
/// every child with every child cost 4,000,000 steps.
#[test]
fn a_thousand_two_character_words_with_distinct_first_characters() {
    let words: Vec<String> = (0..1_000_u32)
        .map(|i| {
            let first = char::from_u32(0x4E00 + i).expect("a CJK ideograph");
            let second = char::from_u32(0x8000 + i % 37).expect("a CJK ideograph");
            format!("{first}{second}")
        })
        .collect();
    gate("1000 CJK words", &words);
}

/// 26 heads, each with its own list of 200 tails: 5,200 words, written as a
/// two-level list and as one flat list.
#[test]
fn a_two_level_list_of_twenty_six_by_two_hundred() {
    let tails = keywords(200, 3, 8);
    let heads: Vec<String> = (b'a'..=b'z').map(|c| char::from(c).to_string()).collect();
    let mut ir = Ir::new();
    let branches: Vec<NodeId> = heads
        .iter()
        .map(|head| {
            let head = ir.literal(head);
            let tail = one_of(&mut ir, &tails);
            ir.seq(&[head, tail])
        })
        .collect();
    let root = ir.choice(&branches);
    let started = Instant::now();
    let checked = CheckedPattern::compile(&ir.finish(root, Extent::Search), Limits::default())
        .unwrap_or_else(|e| panic!("26 x 200: {e}"));
    println!(
        "KEYWORDS | 26 x 200 two-level | compiled | {} ms",
        started.elapsed().as_millis()
    );
    assert_eq!(
        checked.ambiguity_analysis(),
        &AmbiguityAnalysis::Unambiguous
    );
    let flat: Vec<String> = heads
        .iter()
        .flat_map(|h| tails.iter().map(move |t| format!("{h}{t}")))
        .collect();
    gate("26 x 200 flat", &flat);
}

/// `length` lower-case letters in which none of `words` occurs, as near as a
/// greedy choice can make it: the worst text for a search, since every letter
/// keeps some prefix alive and the search never stops early. A position where
/// every letter would end a word gets a space.
fn text_without(words: &[String], length: usize) -> String {
    let set: BTreeSet<&str> = words.iter().map(String::as_str).collect();
    let mut rng = SplitMix64::new(SEED ^ 0x7EA7);
    let mut text = String::with_capacity(length);
    while text.len() < length {
        let next = (0..100).find_map(|_| {
            let c = char::from(b'a' + rng.bounded(26) as u8);
            text.push(c);
            let ends_a_word =
                (3..=12.min(text.len())).any(|n| set.contains(&text[text.len() - n..]));
            text.pop();
            (!ends_a_word).then_some(c)
        });
        text.push(next.unwrap_or(' '));
    }
    text
}

/// The gate for M1b's trie: 5,000 keywords, searched for anywhere in 1 MB,
/// within the **default** budgets. Unshared they cost about 10,000 steps a
/// character and stopped after about 10,000 characters.
#[test]
fn five_thousand_keywords_over_a_megabyte() {
    let words = keywords(5_000, 3, 12);
    let checked = CheckedPattern::compile(&list(&words, Extent::Search), Limits::default())
        .expect("compiles");
    let text = text_without(&words, 1_000_000);
    let spaces = text.matches(' ').count();
    let started = Instant::now();
    let (found, usage) = checked.find_with_usage(&text).expect("within budget");
    assert_eq!(found, None);
    println!(
        "KEYWORDS | 5000 keywords over 1 MB, no match | {} steps | {} per character | {spaces} spaces | {} ms",
        usage.steps,
        usage.steps / 1_000_000,
        started.elapsed().as_millis()
    );
    // And with a match at the very end.
    let mut at_end = text.clone();
    at_end.truncate(999_000);
    at_end.push_str("   ");
    at_end.push_str(&words[0]);
    let found = checked
        .find(&at_end)
        .expect("within budget")
        .expect("found");
    assert_eq!(&at_end[found.span], words[0]);
    // Every match, in random text that has many.
    let mut rng = SplitMix64::new(SEED ^ 1);
    let random: String = (0..200_000)
        .map(|_| char::from(b'a' + rng.bounded(26) as u8))
        .collect();
    let started = Instant::now();
    let (all, usage) = checked.find_all_with_usage(&random).expect("within budget");
    assert!(all.len() > 1_000);
    println!(
        "KEYWORDS | 5000 keywords, find_all on 200 kB | {} matches | {} steps | {} memo bytes | {} ms",
        all.len(),
        usage.steps,
        usage.memo_bytes,
        started.elapsed().as_millis()
    );
}
