//! Regressions from the security review of the snippet and module commit.

use safex_lang::{compile, explain, observe, Code, Modules, Options, Parameters};

fn whole(body: &str) -> String {
    format!("pattern p:\n    whole text\n    {body}\n")
}

fn warnings(source: &str) -> Vec<Code> {
    compile(source, None, &Parameters::new(), &Options::default())
        .unwrap_or_else(|e| panic!("{source}\n{e}"))
        .warnings
        .iter()
        .map(|d| d.code)
        .collect()
}

fn explained(source: &str) -> String {
    explain(source, &Parameters::new(), &Options::default()).expect("explains")
}

/// `aaaaa` is `a, aa a, a` and `a, aaa a`: two derivations, told apart only
/// by where one round ends and the next begins. The separator can hold an
/// item's text, so since SAFEX20 §7.5 these are refused, not warned about.
#[test]
fn low1_a_split_between_later_rounds_is_not_called_clean() {
    for body in [
        "any number of \"a\", separated by at least 1 of \"a\"",
        "at most 3 of \"a\", separated by at least 1 of \"a\"",
        "\"a\", repeated, separated by between 1 and 2 of \"a\"",
    ] {
        let source = whole(body);
        let refused = compile(&source, None, &Parameters::new(), &Options::default())
            .expect_err("split two ways");
        assert_eq!(refused.codes(), [Code::AmbiguousSeparator], "{body}");
        let text = explained(&source);
        assert!(!text.contains("issues: none found"), "{body}\n{text}");
    }
}

#[test]
fn low1_rounds_that_cannot_be_mistaken_stay_clean() {
    for body in [
        "any number of \"a\", separated by \"b\"",
        "at least 1 of between 1 and 2 of \"a\", separated by \",\"",
        "letters, repeated, separated by \",\"",
        "at most 2 of \"a\", separated by at least 1 of \"b\"",
    ] {
        assert_eq!(warnings(&whole(body)), [], "{body}");
    }
}

/// SAFEX23 §4.4 item 4 and §11.7: hiding a capture does not make it legal.
#[test]
fn info1_a_capturing_snippet_is_refused_under_except_and_wrapped() {
    let lib = "snippet s:\n    capture y: \"a\"\n";
    for body in [
        "s, except \"b\"",
        "\"a\" or \"b\", except s",
        "optionally wrapped in \"(\" and \")\": s",
    ] {
        let source = format!("{lib}{}", whole(body));
        let e = compile(&source, None, &Parameters::new(), &Options::default())
            .map(|_| ())
            .expect_err(body);
        assert!(e.codes().contains(&Code::Placement), "{body}: {e}");
    }
}

/// Six levels of long names, twenty at a time, `outer` times over.
fn long_names(outer: usize, patterns: usize) -> String {
    let n = "n".repeat(200);
    let mut out = format!("snippet c0:\n    capture {n}: \"a\"\n");
    for i in 1..6 {
        out.push_str(&format!("snippet c{i}:\n    capture {n}: c{}\n", i - 1));
    }
    out.push_str("snippet dd:\n");
    for i in 0..20 {
        out.push_str(&format!("    capture g{i}: c5\n"));
    }
    for p in 0..patterns {
        out.push_str(&format!("pattern p{p}:\n    whole text\n"));
        for i in 0..outer {
            out.push_str(&format!("    capture h{i}: dd\n"));
        }
    }
    out
}

#[test]
fn low3_the_report_does_not_amplify_the_source() {
    let source = long_names(3, 64);
    let text = explained(&source);
    let limit = Options::default().explain.max_report_bytes;
    assert!(limit <= 256 * 1024);
    assert!(
        text.len() <= limit + 1024,
        "{} B from {} B",
        text.len(),
        source.len()
    );
    assert!(text.contains(" more"), "the cut is said");
    assert!(
        text.contains("\npattern p63 "),
        "every pattern is still listed"
    );
    // One pattern's list is short on its own.
    let one = explained(&long_names(3, 1));
    assert!(one.contains("captures: "), "{one}");
    assert!(one.contains("more"), "{one}");
    assert!(one.len() < 16 * 1024, "{}", one.len());
}

/// However small the limit, what was left out is never silent.
#[test]
fn low3_a_cut_report_says_so() {
    let source = long_names(3, 8);
    for limit in [0, 100, 2000] {
        let mut options = Options::default();
        options.explain.max_report_bytes = limit;
        let text = explain(&source, &Parameters::new(), &options).expect("explains");
        assert!(text.len() <= limit + 512, "{limit}: {}", text.len());
        assert!(text.contains("NOT SHOWN"), "{limit}: {text}");
        assert!(!text.contains("issues: none"), "{limit}: {text}");
    }
}

/// `n` stops in one step, used `uses` times in each of `patterns` patterns.
fn many_stops(n: usize, uses: usize, patterns: usize) -> String {
    let stops: Vec<String> = (0..n).map(|i| format!("\"q{i:03}\"")).collect();
    let mut out = format!(
        "snippet st:\n    text up to one of {}\nsnippet tt:\n",
        stops.join(", ")
    );
    out.push_str(&"    st\n".repeat(uses));
    for p in 0..patterns {
        out.push_str(&format!("pattern p{p}:\n    whole text\n    tt\n"));
    }
    out
}

/// The stop list is compared pairwise. That is work for the one step that was
/// written, not for each place it is used. The comparisons are counted, not
/// timed: a loaded machine is not a defect.
#[test]
fn low4_a_stop_list_is_checked_once_however_often_it_is_used() {
    let patterns = 64;
    let compared = |stops: usize, uses: usize| -> u64 {
        let source = many_stops(stops, uses, patterns);
        observe::stop_comparisons(&source, &Modules::none(), &Options::default())
            .unwrap_or_else(|e| panic!("{e}"))
    };
    for stops in [16, 256] {
        // Once per pattern: every ordered pair of different stops.
        let once = (patterns * stops * (stops - 1)) as u64;
        for uses in [1, 256, 290] {
            assert_eq!(compared(stops, uses), once, "{stops} stops, {uses} uses");
        }
    }
}

/// LOW-A: two steps that each run at most once, written without parentheses.
#[test]
fn a_two_ways_through_steps_that_run_at_most_once_are_not_clean() {
    for source in [
        whole("optional optional \"b\""),
        whole("at most 1 of at most 1 of \"b\""),
        whole("optional any number of \"b\""),
        whole("optional before \"-\"\n    \"-\""),
        "snippet m:\n    optional \"b\"\npattern p:\n    whole text\n    optional m\n".to_owned(),
    ] {
        assert!(!warnings(&source).is_empty(), "no warning:\n{source}");
        let out = explained(&source);
        assert!(!out.contains("issues: none found"), "{out}");
    }
}

/// LOW-C: wherever the limit falls, nothing goes missing without a word.
#[test]
fn c_no_limit_drops_text_silently() {
    let source: String = (0..3)
        .map(|i| format!("pattern p{i}:\n    whole text\n    optional \"a\"\n    optional \"a\"\n"))
        .collect();
    let with = |limit: usize| {
        let mut options = Options::default();
        options.explain.max_report_bytes = limit;
        explain(&source, &Parameters::new(), &options).expect("explains")
    };
    let full = with(1 << 20);
    assert!(full.contains("warning["), "{full}");
    let silent: Vec<usize> = (0..=full.len() + 1)
        .filter(|&limit| {
            let out = with(limit);
            out != full && !out.contains("NOT SHOWN")
        })
        .collect();
    assert!(silent.is_empty(), "silently cut at {silent:?}");
}

/// INFO-1: only `1`, wherever on the line it is written.
#[test]
fn d_only_version_one_is_accepted_wherever_it_stands() {
    use safex_lang::{parse, SourceLimits};
    let body = "pattern p:\n    whole text\n    \"a\"\n";
    for gap in [1, 100, 1000] {
        let gap = " ".repeat(gap);
        let ok = format!("safex{gap}1\n{body}");
        assert!(parse(&ok, &SourceLimits::default()).is_ok(), "{ok}");
        for version in ["01", "001", "2", "10", "99999999999999999999"] {
            for rest in [body, "this is not version one syntax ((\n"] {
                let source = format!("safex{gap}{version}\n{rest}");
                let e = parse(&source, &SourceLimits::default()).expect_err(&source);
                assert_eq!(e.codes(), [Code::LanguageVersion], "{source}");
            }
        }
    }
}

/// INFO-2: names cut at the same place are still told apart.
#[test]
fn e_cut_capture_names_stay_distinct() {
    let stem = "n".repeat(90);
    let source = whole(&format!(
        "capture {stem}b: digits\n    \"-\"\n    capture {stem}c: digits"
    ));
    let out = explained(&source);
    let line = out
        .lines()
        .find(|l| l.trim_start().starts_with("captures: "))
        .expect("captures");
    let names: Vec<&str> = line
        .trim_start()
        .trim_start_matches("captures: ")
        .split("; ")
        .map(|entry| entry.split(" (").next().unwrap_or(""))
        .collect();
    assert_eq!(names.len(), 2, "{line}");
    assert_ne!(names[0], names[1], "{line}");
}
