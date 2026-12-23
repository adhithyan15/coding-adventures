//! # The ReDoS corpus
//!
//! The classic regexes that take exponential or polynomial time in a
//! backtracking engine, each with the text that triggers it. Every one must be
//! **flagged by `explain`**, and either be refused or compile to a program
//! whose work on the attack text stays within the modelled linear bound.

use safex_regex::{compile, explain, CaptureMode, Exposure, Options};
use safex_vm::modelled_step_bound;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Expect {
    Exponential,
    Polynomial,
    Rescan,
}
use Expect::{Exponential, Polynomial, Rescan};

/// (pattern, what it is, the repeated part of the attack, its end)
const CORPUS: &[(&str, Expect, &str, &str)] = &[
    (r"(a+)+$", Exponential, "a", "!"),
    (r"^(a+)+$", Exponential, "a", "!"),
    (r"(a*)*$", Exponential, "a", "!"),
    (r"(a|a)*$", Exponential, "a", "!"),
    (r"(a|aa)+$", Exponential, "a", "!"),
    (r"(a|a?)+$", Exponential, "a", "!"),
    (r"^(\w+\s?)*$", Exponential, "a", "!"),
    (r"([a-zA-Z]+)*$", Exponential, "a", "!"),
    (r"(\d+)*$", Exponential, "1", "!"),
    (r"^(\d|\w)+$", Exponential, "1", "!"),
    (r"(?:a{1,3})*$", Exponential, "a", "!"),
    (r"^(([a-z])+.)+[A-Z]([a-z])+$", Exponential, "a", "!"),
    (r"^([a-z0-9]+[._-]?)*@[a-z]+$", Exponential, "a", "!"),
    (r"^\s*(\S+\s*)*$", Exponential, "a ", "!"),
    (r#""(\\.|[^"])*"$"#, Exponential, r"\a", ""),
    (r"^a*a*$", Polynomial, "a", "!"),
    (r"\d+\d+$", Polynomial, "1", "!"),
    (r"^(.*),(.*),(.*)$", Polynomial, ",", "!\n!"),
    (r"^\s*[^x]*\s*x$", Polynomial, " ", "!"),
    (r"(.*a){3}", Polynomial, "a", "\n"),
    (r"^[\w.]+\.?[\w.]+@x$", Polynomial, "a", "!"),
    (r"\s+$", Rescan, " ", "!"),
    (r"a+b", Rescan, "a", "!"),
    (r"[0-9]+px$", Rescan, "1", "!"),
];

#[test]
fn every_classic_is_flagged_and_runs_in_linear_work() {
    let mut refused_with_captures = 0;
    for &(pattern, expected, unit, end) in CORPUS {
        for options in [Options::rust(), Options::ecmascript("u")] {
            let report = explain(pattern, &options);
            let got = match report.backtracking {
                Exposure::Exponential { .. } => Some(Exponential),
                Exposure::Polynomial { .. } => Some(Polynomial),
                Exposure::Rescan { .. } => Some(Rescan),
                Exposure::Possible { .. } | Exposure::NoneFound | Exposure::NotAnalysed => None,
            };
            assert_eq!(got, Some(expected), "{pattern}: {report}");
            let text = format!("{report}");
            assert!(text.contains("backtracking engines:"), "{text}");
        }
        // Refused only for captures inside a repetition; without them, run.
        let re = match compile(pattern, &Options::rust()) {
            Ok(re) => re,
            Err(rejection) => {
                refused_with_captures += 1;
                assert_eq!(rejection.diagnostics[0].code.as_str(), "SFX-DIA-013");
                compile(pattern, &Options::rust().captures(CaptureMode::Discard)).unwrap()
            }
        };
        let theirs = regex::Regex::new(pattern).unwrap();
        for length in [100_usize, 2_000] {
            let attack = unit.repeat(length) + end;
            let (found, usage) = re.checked().find_with_usage(&attack).unwrap();
            let bound =
                modelled_step_bound(re.checked().weighted_size(), attack.chars().count() as u64)
                    .unwrap();
            assert!(
                usage.steps <= bound,
                "{pattern}: {} steps over the bound {bound}",
                usage.steps
            );
            assert_eq!(
                found.map(|m| m.span),
                theirs.find(&attack).map(|m| m.range())
            );
        }
        println!(
            "REDOS | {pattern} | {expected:?} | P = {}",
            re.checked().weighted_size()
        );
    }
    println!(
        "REDOS | {} patterns, {refused_with_captures} need captures discarded",
        CORPUS.len()
    );
}

/// The analysis must not cry wolf on ordinary patterns.
#[test]
fn ordinary_patterns_are_not_flagged() {
    for pattern in [
        r"^\d{4}-\d{2}-\d{2}$",
        r"^[a-z]+(-[a-z]+)*$",
        r"^(?:\d{1,3}\.){3}\d{1,3}$",
        r"^#[0-9a-f]{6}$",
        r"^(?:ab|cd)*$",
        r"^[^@]+@[^@]+$",
        r"^a*b*c*$",
        r"abc",
        r"^\w+",
        r"^(?:a+b)+$",
        r#""[^"]*""#,
    ] {
        let report = explain(pattern, &Options::rust());
        assert_eq!(
            report.backtracking,
            Exposure::NoneFound,
            "{pattern}: {report}"
        );
    }
}

#[test]
fn a_pattern_past_the_analysis_budget_says_so() {
    let report = explain(&"a".repeat(1_000), &Options::rust());
    assert_eq!(report.backtracking, Exposure::NotAnalysed);
    assert!(report.to_string().contains("not analysed"));
}
