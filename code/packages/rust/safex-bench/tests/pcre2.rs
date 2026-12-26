//! The chunked PCRE2 search answers as one unanchored call does. Needs the
//! `pcre2` feature (and the library): `cargo test --features pcre2`. The BUILD
//! tests the chunk rules alone, in `smoke.rs`.
#![cfg(feature = "pcre2")]

use safex_bench::inputs::{attack, attack_families};
use safex_bench::pcre2::{Cuts, Outcome, Pcre2, CHUNK_BYTES};

/// The same pattern searched in one call: a chunk rule that never cuts.
fn one_call(pattern: &str, text: &str) -> Outcome {
    Pcre2::new(pattern, 10_000_000)
        .unwrap()
        .search_unchunked(text)
}

const PATTERNS: &[&str] = &[
    "a*b",
    "x",
    "z$",
    r"\bfoo\b",
    "(?<=a)b",
    "ab|ba",
    r"(\d+)*x",
    "^(a+)+$",
    ".*foo",
    "(?s).*foo",
    "(?m)^b",
    "é+x",
    r"[a-c]{3}\n?d",
    "(?=.*q)a",
];

/// Texts with matches early, late, across a cut and nowhere; with
/// newlines and two-byte characters.
fn texts() -> Vec<String> {
    let mut texts = vec![String::new(), "foo".to_owned()];
    for at in [
        0,
        CHUNK_BYTES - 1,
        CHUNK_BYTES,
        CHUNK_BYTES + 1,
        3 * CHUNK_BYTES,
    ] {
        for needle in ["b", "ab", "x", "foo", "\nb", "abcd", "ééx", "q"] {
            let mut text = "a".repeat(at);
            text.push_str(needle);
            text.push_str(&"ca\n".repeat(200));
            texts.push(text);
        }
    }
    texts.push("é".repeat(700));
    texts.push("a\n".repeat(700));
    texts
}

#[test]
fn chunks_answer_as_one_call_does() {
    let mut compared = 0;
    for pattern in PATTERNS {
        let mut chunked = Pcre2::new(pattern, 10_000_000).unwrap();
        for text in texts() {
            assert_eq!(
                chunked.search_until(&text, &mut || false),
                one_call(pattern, &text),
                "{pattern:?} on {} bytes",
                text.len()
            );
            compared += 1;
        }
        for family in attack_families(pattern, 8) {
            for length in [100, 2_000] {
                let text = attack(&family, length);
                assert_eq!(
                    chunked.search_until(&text, &mut || false),
                    one_call(pattern, &text),
                    "{pattern:?} on an attack of {length}"
                );
                compared += 1;
            }
        }
    }
    assert!(compared > 500, "{compared}");
}

#[test]
fn each_pattern_is_cut_by_its_own_rule() {
    let cuts = |p: &str| Pcre2::new(p, 1_000).unwrap().cuts();
    assert_eq!(cuts("a*b"), Cuts::Anywhere);
    assert_eq!(cuts("^a"), Cuts::None);
    // PCRE2 anchors a leading `.*` under `(?s)`, and otherwise starts it at
    // line starts.
    assert_eq!(cuts("(?s).*foo"), Cuts::None);
    assert_eq!(cuts(".*foo"), Cuts::AfterNewline);
    // `\G` and backtracking verbs keep one call, and then no deadline holds.
    assert_eq!(cuts(r"a\Gb"), Cuts::None);
    assert_eq!(cuts("a(*COMMIT)b|ac"), Cuts::None);
    let holds = |p: &str| Pcre2::new(p, 1_000).unwrap().deadline_holds();
    assert!(!holds("a(*COMMIT)b|ac"));
    // Anchored, so one start: bounded without chunks.
    assert!(holds("^a(*COMMIT)b"));
    // An escaped parenthesis is no verb: chunked, with the deadline.
    assert_eq!(cuts(r"\(*\d{3}\)*-\d{4}"), Cuts::Anywhere);
    assert!(holds(r"\(*\d{3}\)*-\d{4}"));
}

/// The deadline stops a search between chunks, and only between them.
#[test]
fn a_search_stops_when_its_deadline_passes() {
    let text = "a".repeat(4 * CHUNK_BYTES);
    let mut engine = Pcre2::new("a*b", 10_000_000).unwrap();
    let mut asked = 0;
    let outcome = engine.search_until(&text, &mut || {
        asked += 1;
        asked == 2
    });
    assert_eq!((outcome, asked), (Outcome::Stopped, 2));
    // An anchored pattern is one call: there is nothing between chunks.
    let mut anchored = Pcre2::new("^a*b", 10_000_000).unwrap();
    let mut asked = 0;
    let outcome = anchored.search_until(&text, &mut || {
        asked += 1;
        true
    });
    assert_eq!((outcome, asked), (Outcome::NoMatch, 0));
}
