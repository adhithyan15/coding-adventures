//! Matching cost (#22639): the slow cases from the issue, the budget that stops
//! them, and the single pass that makes iteration linear.
//!
//! The wall-clock limits are many times what the work takes, so that they fail
//! only on a change of complexity, not on a busy machine.

use regex_engine::{MatchBudget, MatchBudgetExceeded, Regex, RegexBuilder, DEFAULT_MATCH_LIMIT};
use std::time::{Duration, Instant};

const GENEROUS: Duration = Duration::from_secs(60);

fn within<T>(work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = work();
    assert!(start.elapsed() < GENEROUS, "took {:?}", start.elapsed());
    result
}

fn spans(re: &Regex, text: &str) -> Vec<(usize, usize)> {
    re.find_iter(text).map(|m| (m.start(), m.end())).collect()
}

const OVER_DEFAULT: MatchBudgetExceeded = MatchBudgetExceeded {
    limit: DEFAULT_MATCH_LIMIT,
};

#[test]
fn huge_optional_repeats_are_refused_by_is_match() {
    let text = "a".repeat(2_000);
    for pattern in ["(?:a?){60000}b", r"(?:\w?){60000}!"] {
        let re = Regex::new(pattern).unwrap();
        assert_eq!(within(|| re.try_is_match(&text)), Err(OVER_DEFAULT));
        assert_eq!(within(|| re.try_find(&text)), Err(OVER_DEFAULT));
    }
}

#[test]
fn many_groups_are_refused_by_captures() {
    // Each of the 2,000 copies writes a group, and each write copies about
    // 2,000 slots.
    for repeats in [2_000, 20_000] {
        let pattern = format!("{}(?:()a?){{{repeats}}}", "()".repeat(998));
        let re = Regex::new(&pattern).unwrap();
        let text = "a".repeat(64 * 1024);
        assert_eq!(within(|| re.try_captures(&text)).err(), Some(OVER_DEFAULT));
    }
}

#[test]
fn finding_every_match_is_one_pass() {
    // The `a*b` thread lives to the end of the text, so restarting after each
    // match would take 2 x 10^10 character steps here.
    let re = Regex::new("a*b|a").unwrap();
    let text = "a".repeat(200_000);
    within(|| {
        assert_eq!(re.find_iter(&text).count(), 200_000);
        assert_eq!(re.try_find_iter(&text).map(Result::unwrap).count(), 200_000);
        assert_eq!(re.captures_iter(&text).count(), 200_000);
        assert_eq!(re.replace_all(&text, "").len(), 0);
    });
    // And the answer changes as it should when the `b` does arrive.
    let text = "a".repeat(50) + "b" + "aa";
    assert_eq!(spans(&re, &text), [(0, 51), (51, 52), (52, 53)]);
}

#[test]
fn iteration_agrees_with_the_regex_crate_when_threads_outlive_matches() {
    let patterns = [
        "a*b|a",
        "(a*)(b)|(a)",
        "a|aab|b",
        "(?:ab)*c|a",
        "x*y|",
        r"(\w+)@|\w",
        "é*€|é",
        r"(?m)^a*$|a",
        r"\ba+\b!|a",
    ];
    let texts = [
        "",
        "a",
        "aaaa",
        "aaaab",
        "aabab",
        "ababc abab",
        "xxxy xx",
        "me@ you",
        "ééé€éé",
        "aa\naa\n",
        "aaa aaa!",
    ];
    for pattern in patterns {
        let ours = Regex::new(pattern).unwrap();
        let theirs = regex::Regex::new(pattern).unwrap();
        for text in texts {
            let expected: Vec<_> = theirs
                .find_iter(text)
                .map(|m| (m.start(), m.end()))
                .collect();
            assert_eq!(spans(&ours, text), expected, "{pattern:?} on {text:?}");
            assert_eq!(
                ours.replace_all(text, "<$1$2>"),
                theirs.replace_all(text, "<${1}${2}>"),
                "{pattern:?} on {text:?}"
            );
        }
    }
}

#[test]
fn ordinary_searches_fit_the_default_budget() {
    let text = "the quick brown fox jumps over the lazy dog. ".repeat(20_000);
    for pattern in [
        "lazy dog",
        r"\bfox\b",
        r"(\w+) (\w+)\.",
        "(?i)QUICK|zebra",
        "z+",
    ] {
        let re = Regex::new(pattern).unwrap();
        within(|| {
            assert_eq!(re.try_is_match(&text), Ok(re.is_match(&text)));
            assert_eq!(re.try_find(&text), Ok(re.find(&text)));
            let found: Result<Vec<_>, _> = re.try_find_iter(&text).collect();
            assert_eq!(found.unwrap(), re.find_iter(&text).collect::<Vec<_>>());
            let groups = re.try_captures(&text).unwrap();
            assert_eq!(
                groups.map(|c| c.get(0).map(|m| m.range())),
                re.captures(&text).map(|c| c.get(0).map(|m| m.range())),
            );
        });
    }
}

#[test]
fn a_limit_of_zero_refuses_everything() {
    let re = RegexBuilder::new("a").match_limit(0).build().unwrap();
    let none = MatchBudgetExceeded { limit: 0 };
    assert_eq!(re.try_is_match("a"), Err(none));
    assert_eq!(re.try_is_match(""), Err(none));
    assert_eq!(re.try_find("a"), Err(none));
    assert_eq!(re.try_captures("a").err(), Some(none));
    let mut found = re.try_find_iter("aaa");
    assert_eq!(found.next(), Some(Err(none)));
    assert_eq!(found.next(), None);
    // The plain methods take no notice.
    assert!(re.is_match("a"));
}

#[test]
fn a_search_that_runs_out_part_way_yields_one_error_and_stops() {
    let re = RegexBuilder::new("a").match_limit(400).build().unwrap();
    let text = "a".repeat(100);
    let found: Vec<_> = re.try_find_iter(&text).collect();
    let matches = found.iter().filter(|result| result.is_ok()).count();
    assert!(matches > 0 && matches < 100, "{matches} matches");
    assert_eq!(found.len(), matches + 1);
    assert_eq!(found[matches], Err(MatchBudgetExceeded { limit: 400 }));
}

#[test]
fn every_limit_gives_either_the_right_answer_or_the_error() {
    let text = "xx ab12 cd34 xx";
    for limit in 0..1_200 {
        let re = RegexBuilder::new(r"([a-z]+)(\d+)")
            .match_limit(limit)
            .build()
            .unwrap();
        let over = MatchBudgetExceeded { limit };
        match re.try_is_match(text) {
            Ok(found) => assert!(found),
            Err(error) => assert_eq!(error, over),
        }
        match re.try_find(text) {
            Ok(found) => assert_eq!(found, re.find(text)),
            Err(error) => assert_eq!(error, over),
        }
        match re.try_captures(text) {
            Ok(found) => assert_eq!(found.unwrap().get(2).unwrap().as_str(), "12"),
            Err(error) => assert_eq!(error, over),
        }
        let found: Result<Vec<_>, _> = re.try_find_iter(text).collect();
        match found {
            Ok(found) => assert_eq!(found, re.find_iter(text).collect::<Vec<_>>()),
            Err(error) => assert_eq!(error, over),
        }
    }
}

#[test]
fn one_budget_can_be_shared_and_topped_up() {
    let re = Regex::new("b").unwrap();
    let text = "a".repeat(100);
    let mut budget = MatchBudget::new(10_000);
    assert_eq!(re.try_is_match_with(&text, &mut budget), Ok(false));
    let cost = 10_000 - budget.remaining();
    assert!(cost >= 100, "a search is charged at least its text: {cost}");

    let mut budget = MatchBudget::new(cost);
    assert_eq!(re.try_is_match_with(&text, &mut budget), Ok(false));
    assert_eq!(budget.remaining(), 0);
    let error = re.try_is_match_with(&text, &mut budget).unwrap_err();
    assert_eq!(error.limit, cost);
    assert_eq!(
        error.to_string(),
        format!("match budget of {cost} work units exceeded")
    );

    budget.grant(cost);
    assert_eq!(re.try_is_match_with(&text, &mut budget), Ok(false));
    budget.grant(u64::MAX);
    budget.grant(u64::MAX);
    assert_eq!(budget.remaining(), u64::MAX);
}

#[test]
fn a_compiled_pattern_reports_its_size() {
    let size = |pattern: &str| {
        let re = Regex::new(pattern).unwrap();
        (re.program_size(), re.class_range_count())
    };
    let (literal, none) = size("x");
    assert_eq!(none, 0);
    assert_eq!(size("x{100}").0, literal + 99);
    // A repetition copies instructions but shares the class table.
    assert_eq!(size("[a-cx]").1, 2);
    assert_eq!(size("[a-cx]{100}"), (literal + 99, 2));
    // Two classes written are two tables, even when they are equal.
    assert_eq!(size("[a-cx][a-cx]").1, 4);
}

#[test]
fn a_rejected_empty_match_drops_the_branches_after_it() {
    // The worked example beside `Scan::step`.
    let re = Regex::new("a|(?:)|b").unwrap();
    assert_eq!(spans(&re, "ab"), [(0, 1), (2, 2)]);
}
