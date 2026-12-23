//! # Property tests: the front end against the `regex` crate
//!
//! For every generated pattern the front end accepts, `regex` must accept it
//! too, and the two must agree on every text: whether it matches (under each
//! API mode), where (leftmost-first), every group, and every further match.
//!
//! Each run is seeded, so a failure reproduces from its printed case number.

mod support;

use safex_regex::{compile, ApiMode, CaptureMode, Options, RegexPattern};
use safex_vm::ir::{AmbiguityPolicy, MatchPolicy};
use safex_vm::{CheckedPattern, Limits};
use std::collections::BTreeMap;
use std::ops::Range;
use support::{flags, pattern, random_text, texts, Seeded, Syntax};

const SEED: u64 = 0x5AFE_2700_0001;
const PATTERNS: u64 = 24_000;

/// The same pattern in the `regex` crate, anchored as the API mode asks.
pub fn oracle(source: &str, flags: &str, api: ApiMode) -> Result<regex::Regex, regex::Error> {
    let source = match api {
        ApiMode::Search => source.to_owned(),
        ApiMode::AtStart => format!(r"\A(?:{source})"),
        ApiMode::FullMatch => format!(r"\A(?:{source})\z"),
    };
    regex::RegexBuilder::new(&source)
        .case_insensitive(flags.contains('i'))
        .multi_line(flags.contains('m'))
        .dot_matches_new_line(flags.contains('s'))
        .crlf(flags.contains('R'))
        .build()
}

type Found = Option<(Range<usize>, Vec<Option<Range<usize>>>)>;

fn theirs(re: &regex::Regex, text: &str) -> Found {
    re.captures(text).map(|c| {
        let whole = c.get(0).expect("group 0").range();
        let groups = (1..c.len()).map(|i| c.get(i).map(|m| m.range())).collect();
        (whole, groups)
    })
}

fn ours(re: &RegexPattern, text: &str) -> Found {
    re.find(text)
        .expect("within budget")
        .map(|m| (m.span, m.groups))
}

#[test]
fn accepted_patterns_agree_with_the_regex_crate() {
    let mut accepted = 0_u64;
    let mut generated = 0_u64;
    let mut checks = 0_u64;
    let mut matched = 0_u64;
    let mut derived = 0_u64;
    let mut with_captures = 0_u64;
    let mut refused: BTreeMap<&str, u64> = BTreeMap::new();
    while accepted < PATTERNS {
        let case = generated;
        generated += 1;
        let mut g = Seeded::new(SEED + case);
        let source = pattern(&mut g, Syntax::Rust);
        let flags = flags(&mut g, Syntax::Rust);
        let api = match g.0.bounded(6) {
            0 => ApiMode::FullMatch,
            1 => ApiMode::AtStart,
            _ => ApiMode::Search,
        };
        let mut options = Options::rust().api(api);
        options.flags = flags;
        if g.chance(8) {
            options = options.captures(CaptureMode::Discard);
        }
        let re = match compile(&source, &options) {
            Ok(re) => re,
            Err(rejection) => {
                *refused
                    .entry(rejection.diagnostics[0].code.as_str())
                    .or_default() += 1;
                continue;
            }
        };
        accepted += 1;
        let expected = oracle(&source, flags, api)
            .unwrap_or_else(|e| panic!("case {case}: accepted {source:?} but regex says {e}"));
        let (inputs, from_tree) = texts(&mut g, &re.translation().pattern);
        derived += from_tree as u64;
        with_captures += u64::from(re.translation().slots.iter().any(Option::is_some));
        for text in &inputs {
            checks += 1;
            let mut want = theirs(&expected, text);
            if options.captures == CaptureMode::Discard {
                if let Some((_, groups)) = &mut want {
                    groups.iter_mut().for_each(|g| *g = None);
                }
            }
            let got = ours(&re, text);
            // The crate forgets groups under `{0}`; they never take part.
            if let (Some((_, got)), Some((_, want))) = (&got, &mut want) {
                want.resize(got.len().max(want.len()), None);
            }
            assert_eq!(
                got, want,
                "case {case}: {source:?} flags {flags:?} {api:?} on {text:?}"
            );
            assert_eq!(re.is_match(text).unwrap(), want.is_some(), "case {case}");
            matched += u64::from(want.is_some());
            if api == ApiMode::Search {
                let all: Vec<_> = re
                    .find_all(text)
                    .unwrap()
                    .iter()
                    .map(|m| m.span.clone())
                    .collect();
                let want: Vec<_> = expected.find_iter(text).map(|m| m.range()).collect();
                assert_eq!(
                    all, want,
                    "case {case}: find_all {source:?} {flags:?} on {text:?}"
                );
            }
        }
    }
    println!(
        "PROPERTY patterns generated {generated}, accepted {accepted} (with captures \
         {with_captures}), texts {checks} ({derived} derived from the tree), matching {matched}"
    );
    println!("PROPERTY first refusal of the others: {refused:?}");
    assert!(accepted >= 20_000);
    assert!(matched > checks / 5, "the texts must exercise matches");
    assert!(matched < checks * 4 / 5, "and misses");
}

/// Short strings of syntax characters: most are refused, and whatever is
/// accepted must be valid for `regex` and agree with it.
#[test]
fn accepted_syntax_soup_agrees_with_the_regex_crate() {
    const PIECES: &[&str] = &[
        "a",
        "b",
        "(",
        ")",
        "[",
        "]",
        "{",
        "}",
        "?",
        "*",
        "+",
        "|",
        "^",
        "$",
        ".",
        "\\",
        "-",
        ",",
        ":",
        "<",
        ">",
        "=",
        "!",
        "&",
        "~",
        "1",
        "2",
        "0",
        "d",
        "w",
        "p",
        "x",
        "u",
        "i",
        "m",
        "s",
        "R",
        "P",
        "#",
        " ",
        "b",
        "B",
        "A",
        "z",
        "[:alpha:]",
        "(?",
        "[^",
        "\\\\",
    ];
    let mut accepted = 0_u64;
    for case in 0..400_000_u64 {
        let mut g = Seeded::new(SEED ^ (case << 1));
        let source: String = (0..g.0.bounded(10)).map(|_| g.pick(PIECES)).collect();
        let Ok(re) = compile(&source, &Options::rust()) else {
            continue;
        };
        accepted += 1;
        let expected = oracle(&source, "", ApiMode::Search)
            .unwrap_or_else(|e| panic!("case {case}: accepted {source:?} but regex says {e}"));
        for _ in 0..4 {
            let text = random_text(&mut g);
            assert_eq!(
                ours(&re, &text),
                theirs(&expected, &text),
                "case {case}: {source:?} on {text:?}"
            );
        }
    }
    println!("PROPERTY syntax soup: 400000 strings, {accepted} accepted and compared");
    assert!(accepted > 20_000);
}

/// Leftmost-longest is what SafeX source does. On the same tree it agrees on
/// whether there is a match and where it starts, never ends earlier, and
/// sometimes ends later: which is why the front end keeps leftmost-first.
#[test]
fn leftmost_longest_differs_only_in_where_a_match_ends() {
    let (mut compared, mut different) = (0_u64, 0_u64);
    for case in 0..6_000_u64 {
        let mut g = Seeded::new(SEED ^ 0x11 ^ (case << 8));
        let source = pattern(&mut g, Syntax::Rust);
        let Ok(re) = compile(&source, &Options::rust().captures(CaptureMode::Discard)) else {
            continue;
        };
        let mut longest = re.translation().pattern.clone();
        longest.policies.match_policy = MatchPolicy::LeftmostLongest;
        longest.policies.ambiguity = AmbiguityPolicy::Report;
        let longest = CheckedPattern::compile(&longest, Limits::default()).unwrap();
        for text in texts(&mut g, &re.translation().pattern).0 {
            compared += 1;
            let first = re.find(&text).unwrap().map(|m| m.span);
            let other = longest.find(&text).unwrap().map(|m| m.span);
            match (first, other) {
                (None, None) => {}
                (Some(a), Some(b)) => {
                    assert_eq!(a.start, b.start, "{source:?} on {text:?}");
                    assert!(b.end >= a.end, "{source:?} on {text:?}");
                    different += u64::from(a != b);
                }
                other => panic!("{source:?} on {text:?}: {other:?}"),
            }
        }
    }
    println!("PROPERTY leftmost-longest: {compared} texts, {different} with a longer match");
    assert!(different > 100);
}
