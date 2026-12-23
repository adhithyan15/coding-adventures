//! # Families `explain` once called clean
//!
//! Each of these blows up, or could, in a backtracking engine, and each was
//! reported as `NoneFound` by an earlier version. The rule they enforce:
//! **`NoneFound` only when the whole structure was analysed exactly**. Any
//! shortcut or lost structure must give a flag or `NotAnalysed`.
//!
//! Every family is written with a few mutations (another letter, captures or
//! not, other counts), so a fix cannot be a match on one spelling.

use safex_regex::{compile, explain, CaptureMode, Explanation, Exposure, FindingKind, Options};

fn both() -> [Options<'static>; 2] {
    [Options::rust(), Options::ecmascript("u")]
}

/// The pattern as written, with `x` for `a`, and with capturing groups made
/// non-capturing and back.
fn mutations(pattern: &str) -> Vec<String> {
    let mut all = vec![pattern.to_owned()];
    all.push(pattern.replace('a', "q").replace('b', "z"));
    all.push(if pattern.contains("(?:") {
        pattern.replace("(?:", "(")
    } else {
        pattern
            .replace('(', "(?:")
            .replace("(?:?", "(?")
            .replace(r"\(?:", r"\(")
    });
    all
}

fn flagged(report: &Explanation) -> bool {
    matches!(
        report.backtracking,
        Exposure::Exponential { .. }
            | Exposure::Polynomial { .. }
            | Exposure::Rescan { .. }
            | Exposure::Possible { .. }
    )
}

#[test]
fn counted_repetitions_are_not_cut_short() {
    for pattern in [
        r"^(?:a|a){30}b",
        r"^(a|a){30}b",
        r"^(?:a|a){4,40}b",
        r"^(?:a{1,100}){1,100}$",
        r"^(a{1,100}){1,100}$",
        r"^(?:a{1,8}){20}$",
        r"^(?:a|aa){25}$",
        r"^(?:a+){10}b",
        r"^(.*a){12}$",
    ] {
        for options in both() {
            for pattern in mutations(pattern) {
                let report = explain(&pattern, &options);
                assert!(flagged(&report), "{pattern}: {report}");
            }
        }
    }
    // Too many ways to be walked, though no loop grows with the input.
    for pattern in [
        r"^(?:a?){30}a{30}$",
        &format!("^{}{}$", "a?".repeat(25), "a".repeat(25)),
        &format!("^{}b$", "(?:a|a)".repeat(30)),
        &format!("^{}b$", "(?:|)".repeat(30)),
    ] {
        let report = explain(pattern, &Options::rust());
        assert_ne!(
            report.backtracking,
            Exposure::NoneFound,
            "{pattern}: {report}"
        );
    }
}

/// The counts are written out, so the degree is exact. (It was once read
/// from three copies and given as "at least".)
#[test]
fn a_degree_over_a_count_is_read_from_every_copy() {
    for (pattern, degree) in [
        (r"^(a+){10}$", "about n^10 "),
        (r"^(?:\d+){10}$", "about n^10 "),
        (r"^(a+b?){12}$", "about n^12 "),
    ] {
        let report = explain(pattern, &Options::rust()).to_string();
        assert!(report.contains(degree), "{pattern}: {report}");
    }
    let exact = explain("^a*a*$", &Options::rust()).to_string();
    assert!(
        exact.contains("about n^2") && !exact.contains("at least"),
        "{exact}"
    );
}

#[test]
fn a_refused_construct_never_leaves_a_clean_report() {
    for pattern in [
        r"^(?=(a+)+b)a*$",
        r"^(?!(a|a)*b)a*$",
        r"^(?<=(a+)+b)a*$",
        r"^(?>(a|a)*)b$",
        r"^(a|a){20000}$",
        r"^(?:a+){20000}$",
    ] {
        for options in both() {
            for pattern in mutations(pattern) {
                let report = explain(&pattern, &options);
                assert!(flagged(&report), "{pattern}: {report}");
            }
        }
    }
    // Nothing to flag in what is left, but something is missing from it.
    for pattern in [
        r"^(?=x)a$",
        r"^(a)\1$",
        r"(?x)^a a$",
        r"^a{20000}$",
        r"^[a&&b]$",
        r"^\p{Greek}$",
        r"a++b",
        r"^(?i)é$",
    ] {
        let report = explain(pattern, &Options::rust());
        assert_ne!(
            report.backtracking,
            Exposure::NoneFound,
            "{pattern}: {report}"
        );
    }
}

#[test]
fn two_ways_to_match_nothing_inside_a_loop_are_found() {
    for pattern in [
        r"^(?:a(?:b?|c?))*$",
        r"^(?:a(b?|c?))*$",
        r"^(?:(?:b?|c?)a)+$",
        r"^(?:a(?:|))*$",
        r"^(?:a(?:x*|y*))*$",
        r"^(?:a(?:b?|c?)){40}$",
    ] {
        for options in both() {
            let report = explain(pattern, &options);
            assert_ne!(
                report.backtracking,
                Exposure::NoneFound,
                "{pattern}: {report}"
            );
        }
    }
}

#[test]
fn rescans_behind_an_overlapping_prefix_or_a_test_are_found() {
    for pattern in [
        r"\s\s*$",
        r"aa*b",
        r"(?m)\s+$",
        r"(?m)[ \t]+$",
        r"a+\b",
        r"a+\B",
        r"x\w*y",
        r"ab(?:ab)*c",
        r"\w\w\d*;",
        r"a*b|a",
    ] {
        for options in both() {
            let report = explain(pattern, &options);
            assert!(
                matches!(report.backtracking, Exposure::Rescan { .. }),
                "{pattern}: {report}"
            );
        }
    }
    // A prefix the loop cannot read keeps the runs apart.
    for pattern in [r#""[^"]*""#, r"x[0-9]*y", r"#\w*;", r"a+", r"x\w*"] {
        let report = explain(pattern, &Options::rust());
        assert_eq!(
            report.backtracking,
            Exposure::NoneFound,
            "{pattern}: {report}"
        );
    }
}

/// The tables are those of one Unicode version, whatever the host has.
#[test]
fn the_unicode_version_is_pinned_and_said() {
    assert_eq!(safex_regex::UNICODE_VERSION, (16, 0, 0));
    // U+1C89 is an uppercase letter from 16.0; U+A7CE is one from 17.0.
    for options in both() {
        let re = compile(r"\p{Lu}", &options).unwrap();
        assert!(re.is_match("\u{1C89}").unwrap());
        assert!(!re.is_match("\u{A7CE}").unwrap());
    }
    for (pattern, options) in [
        (r"\p{L}", Options::ecmascript("u")),
        (r"\w+", Options::rust()),
        ("é", Options::ecmascript("iu")),
    ] {
        let report = explain(pattern, &options);
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.kind == FindingKind::UnicodeVersion),
            "{pattern}: {report}"
        );
        assert!(report.to_string().contains("Unicode 16.0"));
    }
    assert!(!explain(r"\w+", &Options::ecmascript("u"))
        .to_string()
        .contains("Unicode 16.0"));
}

#[test]
fn a_long_list_of_refusals_is_printed_in_part() {
    let pattern = format!("a{}", "*".repeat(65_000));
    let rejection = compile(&pattern, &Options::rust()).unwrap_err();
    assert!(rejection.diagnostics.len() > 1_000);
    let printed = rejection.to_string();
    assert!(printed.len() < 8_192, "{} bytes", printed.len());
    assert!(printed.contains(" more"), "{printed}");
    assert!(explain(&pattern, &Options::rust()).to_string().len() < 16_384);
}

/// `regex` has no group for what is repeated zero times; ECMAScript does.
#[test]
fn groups_repeated_zero_times_are_counted_as_the_dialect_does() {
    for pattern in ["(){0}", "(a){0}(b)", "(?:x(y)){0,0}(z)", "((a)){0}"] {
        let re = compile(pattern, &Options::rust()).unwrap();
        let found = re.find("abz").unwrap();
        let theirs = regex::Regex::new(pattern).unwrap();
        let groups = found.map_or(0, |m| m.groups.len());
        assert_eq!(groups, theirs.captures_len() - 1, "{pattern}");
        assert_eq!(re.translation().group_names.len(), groups, "{pattern}");
    }
    let re = compile("(a){0}", &Options::ecmascript("u")).unwrap();
    assert_eq!(re.find("a").unwrap().unwrap().groups, [None]);
}

/// A built-in table is charged to the parser once, so the tree stays whole.
#[test]
fn many_uses_of_one_table_are_still_analysed() {
    let pattern = format!("^{}$", r"\w".repeat(120));
    let report = explain(&pattern, &Options::rust());
    assert_eq!(report.backtracking, Exposure::NoneFound, "{report}");
    // The engine's own budget for set ranges still applies to compiling.
    let options = Options::rust().captures(CaptureMode::Discard);
    assert!(compile(&pattern, &options).is_err());
}

/// Each empty branch is one more way through: they multiply.
#[test]
fn many_ways_to_match_nothing_are_counted() {
    let ten = "(?:|||||||||)";
    let wide = format!("(?:{})", "|".repeat(1_000));
    for pattern in [
        format!("^{}b", ten.repeat(13)),
        format!("^{ten}{{13}}b"),
        format!("^{wide}{wide}{wide}b"),
        format!("^{}b", "(?:(?:(?:|)|)|)".repeat(20)),
    ] {
        for options in both() {
            let report = explain(&pattern, &options);
            assert_ne!(
                report.backtracking,
                Exposure::NoneFound,
                "{}: {report}",
                &pattern[..pattern.len().min(60)]
            );
        }
    }
}

/// A bounded number of ways can still be too much work, when each is long
/// and a search tries them from every start.
#[test]
fn a_large_constant_factor_is_not_called_clean() {
    let ways = "(?:a|a){3}".repeat(4);
    for pattern in [
        format!("{ways}a{{200}}b"),
        format!("^{ways}a{{200}}b"),
        format!("^{ways}a*b"),
    ] {
        let report = explain(&pattern, &Options::rust());
        assert_ne!(
            report.backtracking,
            Exposure::NoneFound,
            "{pattern}: {report}"
        );
    }
}

/// A finding read from a count that was modelled gives no degree and no
/// certainty.
#[test]
fn a_modelled_count_is_worded_as_possible() {
    for pattern in [r"^(?:a|b){10}(?:a|c){10}z", r"^(?:a|aa){5}b"] {
        for options in both() {
            let report = explain(pattern, &options).to_string();
            let line = report
                .lines()
                .find(|l| l.starts_with("backtracking engines:"))
                .unwrap_or("");
            assert!(
                !line.contains("n^") && !line.contains("exponential"),
                "{pattern}: {line}"
            );
        }
    }
}
