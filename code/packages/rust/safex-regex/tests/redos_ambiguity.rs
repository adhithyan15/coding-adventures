//! # Ambiguity regressions
//!
//! `explain` decides what a backtracking engine could suffer from the
//! ambiguity of a backtracking NFA (SAFEX21 §7.5). Each case here was once
//! answered wrongly by a heuristic path count:
//!
//! - **F1**: `x+` over a body that can match nothing was called clean, though
//!   the second round gives a second way to read the same character.
//! - **F2**: exponential patterns were understated.
//! - **F3**: linear patterns were reported as exponential or polynomial.
//! - **F4**: assertions and empty groups were not counted in the length of
//!   one attempt.

use safex_regex::{explain, ApiMode, Exposure, Options};

fn both() -> [Options<'static>; 2] {
    [Options::rust(), Options::ecmascript("u")]
}

fn verdict(pattern: &str, options: &Options<'_>) -> Exposure {
    explain(pattern, options).backtracking
}

#[test]
fn f1_one_or_more_over_a_nullable_body_is_exponential() {
    for pattern in [
        r"^(?:(?:a?)+b)*c",
        r"^(?:(?:a|)+b)*c",
        r"^(?:(?:a?){1,}b)*c",
        r"^(?:(?:(?:a?)?)+b)*c",
        r"^(?:(?:a?)+b)*$",
    ] {
        for options in both() {
            let found = verdict(pattern, &options);
            assert!(
                matches!(found, Exposure::Exponential { .. }),
                "{pattern}: {found:?}"
            );
        }
    }
    // A count instead of the outer star: 2^30 ways, read from the count.
    for (pattern, options) in [
        (r"^(?:(?:a?)+b){30}c", Options::ecmascript("u")),
        (r"^(?:(?:a?)+b){24}c", Options::rust()),
    ] {
        let found = verdict(pattern, &options);
        assert!(
            matches!(
                found,
                Exposure::Possible { .. } | Exposure::Exponential { .. }
            ),
            "{pattern}: {found:?}"
        );
    }
    let sticky = r"(?:[^a]a(?:(?:;? )?)+[a;]{0,3}(?:[ab]\s){2}a?)*b{5}b";
    let found = verdict(sticky, &Options::ecmascript("u").api(ApiMode::AtStart));
    assert!(
        matches!(found, Exposure::Exponential { .. }),
        "{sticky}: {found:?}"
    );
}

#[test]
fn f2_exponential_is_not_understated() {
    for pattern in [
        r"^a*a*(?:(?:a|b){5}c|a{5}c)*z",
        r"^a*a*(?:(?:\w|-){5}\.|\w{5}\.)*x",
        r"^(?:(?:a|b){5}c|a{5}c)*z",
        r"^(?:(?:\w|-){5}\.|\w{5}\.)*x",
    ] {
        for options in both() {
            let found = verdict(pattern, &options);
            assert!(
                matches!(found, Exposure::Exponential { .. }),
                "{pattern}: {found:?}"
            );
        }
    }
}

#[test]
fn f3_linear_patterns_are_not_flagged() {
    for pattern in [
        r"^(?:(?:a|x){5}c|a{3}c)*z",
        r"^(?:(?:a|x){5}c)*(?:a{3}c)*z",
        r"^(?:a|b){10}(?:a|c){10}z",
    ] {
        for options in both() {
            let found = verdict(pattern, &options);
            assert_eq!(found, Exposure::NoneFound, "{pattern}");
        }
    }
}

#[test]
fn f4_assertions_and_empty_groups_count_in_an_attempt() {
    for m in [1_000, 8_000] {
        let pattern = format!("a{}{}a\\b", "(?:|)".repeat(9), r"\B(?:)".repeat(m));
        for options in both() {
            let found = verdict(&pattern, &options);
            assert_ne!(found, Exposure::NoneFound, "m = {m}");
        }
    }
}

/// Loops separated by something both can read still share one text.
#[test]
fn a_degree_counts_loops_that_are_not_adjacent() {
    // Two pairs, an `x` apart: k ways in the first, each followed by m^2
    // work in the second.
    let report = explain(r"^a*a*xb*b*$", &Options::rust()).to_string();
    assert!(report.contains("about n^3"), "{report}");
    let report = explain(r"^a*[ax]a*[ax]a*$", &Options::rust()).to_string();
    assert!(report.contains("about n^3"), "{report}");
}

/// An unanchored search adds one degree to what one attempt costs.
#[test]
fn a_search_adds_its_rescans_to_the_degree() {
    let report = explain(r"a*a*b", &Options::rust()).to_string();
    assert!(report.contains("about n^3"), "{report}");
}

/// H1: PCRE2 writes `{m,n}` out as copies, and a copy that read nothing goes
/// on to the next one. Only an unbounded loop is left by an empty round. Each
/// of these was once called clean and has up to 2^n paths in PCRE2.
#[test]
fn an_empty_round_of_a_counted_group_goes_on_to_the_next_copy() {
    for pattern in [
        r"^(?:|a){0,25}b",
        r"^(?:a|){0,30}b",
        r"^(?:a??){0,40}c",
        r"(?:;|){1,30}$",
        r"(?:a??){1,30}$",
        r"(?:\s|b?|){0,12}a{9}b",
    ] {
        let found = verdict(pattern, &Options::rust());
        assert_ne!(found, Exposure::NoneFound, "{pattern}");
    }
    // A body that cannot match nothing has no such paths.
    for pattern in [r"colou?r", r"^(?:a|b){0,30}c"] {
        assert_eq!(
            verdict(pattern, &Options::rust()),
            Exposure::NoneFound,
            "{pattern}"
        );
    }
}

/// M1: when the budget runs out with only the rescan found, the degree is a
/// lower bound. Node takes about n^4.7 on this one.
#[test]
fn a_degree_found_before_the_budget_ran_out_is_a_lower_bound() {
    let pattern = r"a*a*a*a*;(?:(?:ab){80})*;(?:(?:ab){80})*c";
    for options in both() {
        let found = verdict(pattern, &options);
        assert!(
            matches!(found, Exposure::Polynomial { at_least: true, .. }),
            "{found:?}"
        );
    }
}
