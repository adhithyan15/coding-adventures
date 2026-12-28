//! # What `explain` reports

use safex_regex::{explain, ApiMode, Code, Explanation, Exposure, FindingKind, Options, Overlap};

fn kinds(report: &Explanation) -> Vec<&'static str> {
    report.findings.iter().map(|f| f.kind.as_str()).collect()
}

#[test]
fn an_accepted_pattern_gets_a_cost_and_a_safex_reading() {
    let report = explain(r"^[a-z]+(-\d{2})?$", &Options::ecmascript("u"));
    assert!(report.rejection.is_none());
    assert_eq!(report.overlap, Overlap::NoneFound);
    assert!(report.policy_difference.is_none());
    assert!(report.weighted_size.is_some());
    assert_eq!(
        report.safex_source.as_deref(),
        Some(
            "pattern translated:\n  whole text\n  at least 1 of lowercase ascii letter\n  \
             optional (capture group_1: (\"-\", exactly 2 of digit))\n"
        ),
        "{report}"
    );
    let shown = report.to_string();
    for part in ["accepted", "cost:", "overlap: none", "as SafeX source:"] {
        assert!(shown.contains(part), "{shown}");
    }
}

#[test]
fn the_source_rendering_covers_the_constructs_it_offers() {
    let render = |pattern: &str, options: &Options<'_>| explain(pattern, options).safex_source;
    let source = |pattern: &str| {
        render(pattern, &Options::rust())
            .unwrap_or_else(|| panic!("{pattern}: {}", explain(pattern, &Options::rust())))
    };
    assert!(source("abc").contains("anywhere in the text\n  \"abc\""));
    assert!(source("^ab").contains("at the start of the text\n  \"ab\""));
    assert!(source(r#"a"\\\n\t\x01é"#).contains(r#""a\"\\\n\t\u{1}\u{E9}""#));
    assert!(
        source("x(?:a|b)y").contains(r#"("a" or "b")"#) || source("x(?:a|b)y").contains("either")
    );
    assert!(
        source("x(?:ab|cd)y").contains(r#"either ("ab") or ("cd")"#)
            || source("x(?:ab|cd)y").contains("either")
    );
    assert!(source(r"[^a-c]").contains(r#"any character except from "a" to "c""#));
    assert!(source("[a-c_]").contains(r#"("_" or from "a" to "c")"#));
    assert!(source(r"\p{L}").contains("letter"));
    assert!(source("(?s).").contains("any character"));
    assert!(source("a{2,4}b{3,}c?d*e{0,5}").contains("between 2 and 4 of"));
    assert!(source("(?m)^x$").contains("not after (any character except \"\\n\")"));
    assert!(source("(?mR)^x$").contains("start of line"));
    assert!(source("x(?:y|)").contains("optional"));
    assert!(render("a", &Options::rust().api(ApiMode::FullMatch))
        .unwrap()
        .contains("whole text"));
    // No spelling: word boundaries, the empty pattern.
    for pattern in [r"\bx", "", "()", "(?:)*"] {
        assert_eq!(render(pattern, &Options::rust()), None, "{pattern}");
    }
}

#[test]
fn overlap_and_policy_differences_come_with_a_text() {
    let report = explain("a*a*", &Options::rust());
    assert!(report.rejection.is_none());
    let report = explain("(a*)(a*)", &Options::rust().api(ApiMode::FullMatch));
    let Overlap::Ambiguous { witness, steps } = &report.overlap else {
        panic!("{report}");
    };
    assert!(!witness.is_empty());
    assert_eq!(steps.len(), 2);
    assert!(kinds(&report).contains(&"SFX-RX-OVERLAP"));
    assert!(report.safex_source.is_none(), "SafeX would refuse it");
    assert!(report.to_string().contains("can be read two ways"));

    let report = explain("a|ab", &Options::rust());
    let difference = report.policy_difference.clone().expect("a|ab differs");
    assert_eq!(difference.text, "ab");
    assert_eq!(difference.leftmost_first, Some(0..1));
    assert_eq!(difference.leftmost_longest, Some(0..2));
    assert!(kinds(&report).contains(&"SFX-RX-POLICY"));
    assert!(report.to_string().contains("leftmost-longest matches"));
}

#[test]
fn anchors_shorthands_and_dollar_are_noted() {
    let has = |pattern: &str, kind: FindingKind| {
        explain(pattern, &Options::rust())
            .findings
            .iter()
            .any(|f| f.kind == kind)
    };
    assert!(has("abc", FindingKind::Unanchored));
    assert!(has("^abc", FindingKind::Unanchored));
    assert!(!has("^abc$", FindingKind::Unanchored));
    assert!(!has("^a$|^b$", FindingKind::Unanchored));
    assert!(has("^a|b$", FindingKind::PartialAnchor));
    assert!(has("^a|b", FindingKind::PartialAnchor));
    assert!(has(r"\d", FindingKind::Shorthand));
    assert!(has(r"\b", FindingKind::Shorthand));
    assert!(!has(r"\p{L}[0-9]", FindingKind::Shorthand));
    assert!(has("a$", FindingKind::EndAnchor));
    assert!(!has("(?m)a$", FindingKind::EndAnchor));
}

#[test]
fn a_refused_pattern_still_gets_what_can_be_said() {
    let report = explain(r"(\w+)*\1", &Options::rust());
    let rejection = report.rejection.as_ref().expect("refused");
    assert!(rejection
        .diagnostics
        .iter()
        .any(|d| d.code == Code::Backreference));
    assert!(report.to_string().starts_with("refused:"));
    assert!(kinds(&report).contains(&"SFX-RX-EXPONENTIAL"));
    assert_eq!(report.overlap, Overlap::NotChecked);
    assert!(report.safex_source.is_none() && report.weighted_size.is_none());
    // Only captures in the way: the structure is checked without them.
    let report = explain("(a|aa)+", &Options::rust());
    assert!(report.rejection.is_some());
    assert_ne!(report.overlap, Overlap::NotChecked);
    assert!(report.safex_source.is_none());
    // A syntax error leaves nothing to judge.
    let report = explain("(a+)+(", &Options::rust());
    assert_eq!(report.backtracking, safex_regex::Exposure::NotAnalysed);
    // The engine's own refusal.
    let report = explain("(?:a{1000}){1000}", &Options::rust());
    assert!(report.to_string().contains("SFX-LIM-004"), "{report}");
}

#[test]
fn nothing_is_called_safe_and_witnesses_are_escaped() {
    for pattern in ["abc", "(a+)+", "a\u{202E}|a\u{202E}b", "\n|\nx"] {
        let shown = explain(pattern, &Options::rust()).to_string();
        assert!(!shown.contains("is safe"), "{shown}");
        assert!(!shown.contains('\u{202E}'), "{shown}");
    }
}

/// L1: the verdict is about one search, and says so.
#[test]
fn the_report_says_that_iteration_is_not_covered() {
    for options in [Options::rust(), Options::ecmascript("u")] {
        let report = explain(r"a(?:a*b)?", &options).to_string();
        assert!(report.contains("one search"), "{report}");
        assert!(report.contains("not of repeating it"), "{report}");
    }
    // A call with one start has nothing to repeat.
    let once = Options::ecmascript("u").api(ApiMode::FullMatch);
    let report = explain(r"a(?:a*b)?", &once).to_string();
    assert!(!report.contains("not of repeating it"), "{report}");
}

/// L2: Rust's own engine is linear; the verdict is about moving the pattern.
#[test]
fn a_rust_report_says_that_its_own_engine_is_linear() {
    let report = explain(r"(a+)+$", &Options::rust()).to_string();
    assert!(report.contains("`regex` crate is linear"), "{report}");
    assert!(report.contains("PCRE"), "{report}");
    let report = explain(r"(a+)+$", &Options::ecmascript("u")).to_string();
    assert!(!report.contains("`regex` crate"), "{report}");
}

/// Each of these has one reading per character as Rust reads its classes, and
/// two under PCRE2 or Perl, where it is exponential. The first five were once
/// reported clean.
#[test]
fn a_class_another_engine_reads_wider_is_not_cleared() {
    for pattern in [
        // PCRE2, UTF without UCP: `\W`, `\D` and `\S` hold é, ٣ and U+00A0.
        r"^(?:\W|é)*$",
        r"^(?:\D|٣)*$",
        r"^(?:\S|\x{A0})*$",
        // UCP: `[[:alpha:]]` holds é, and `\w` holds the superscript two.
        r"^(?:[[:alpha:]]|é)*$",
        r"^(?:\w|²)*$",
        // The same through a class, a negated class and `(?-u)`.
        r"^(?:[\w;]|²)*$",
        r"^(?:[^\w;]|é)*$",
        r"^(?:[^[:alpha:]]|é)*$",
        r"^(?:[[:^alpha:]]|é)*$",
        r"^(?:(?-u:\w)|é)*$",
        r"^(?:\s|\x{180E})*$",
        r"(?i)^(?:\W|\x{2603}|\w)*$",
        // `\v` is U+000B to Rust, any vertical space to PCRE2 and Perl.
        r"^(?:\v|\n)*$",
        r"^(?:[\v;]|\x{85})*$",
        // `(?i-u)` folds ASCII alone; UTF mode also folds K to U+212A.
        "(?i-u)^(?:k|\u{212A})*$",
    ] {
        let report = explain(pattern, &Options::rust());
        assert!(
            matches!(report.backtracking, Exposure::Exponential { .. }),
            "{pattern}: {:?}",
            report.backtracking
        );
    }
}

/// Widening is for the analysis: what matches is the dialect's own set, and
/// classes that stay apart in every reading stay clean.
#[test]
fn widening_changes_neither_matching_nor_what_stays_apart() {
    let rust = Options::rust();
    for (pattern, text) in [
        (r"^\v$", "\n"),
        (r"^[\v]$", "\n"),
        (r"^(?-u:\w)$", "é"),
        (r"^\w$", "²"),
        (r"^\s$", "\u{180E}"),
        (r"^[[:alpha:]]$", "é"),
    ] {
        let re = safex_regex::compile(pattern, &rust).unwrap();
        assert!(!re.is_match(text).unwrap(), "{pattern}");
    }
    for pattern in [r"^(?:\w+\s)*$", r"^(?:\d|;)*$", r"^(?:\v|a)*$"] {
        assert_eq!(
            explain(pattern, &rust).backtracking,
            Exposure::NoneFound,
            "{pattern}"
        );
    }
    // An ECMAScript pattern is read by ECMAScript engines only.
    for pattern in [r"^(?:\W|é)*$", r"^(?:\v|\n)*$", r"^(?:\w|²)*$"] {
        let found = explain(pattern, &Options::ecmascript("u")).backtracking;
        let clean = pattern != r"^(?:\W|é)*$";
        assert_eq!(found == Exposure::NoneFound, clean, "{pattern}: {found:?}");
    }
}

/// Widened sets have a budget. Past it, silence is not offered.
#[test]
fn widened_sets_that_do_not_fit_leave_the_pattern_not_analysed() {
    let mut options = Options::rust();
    let pattern = r"^(?-u)[\w;]$";
    assert_eq!(explain(pattern, &options).backtracking, Exposure::NoneFound);
    options.front.max_total_ranges = 100;
    assert_eq!(
        explain(pattern, &options).backtracking,
        Exposure::NotAnalysed
    );
}
