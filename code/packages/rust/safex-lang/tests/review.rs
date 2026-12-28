//! Regressions from the security review of the first front end. Each test is
//! about the whole class of the finding, not only the reported source.

use safex_lang::{compile, explain, parse, Code, Diagnostics, Options, Parameters, SourceLimits};

const H: &str = "pattern p:\n    whole text\n    ";

fn run(body: &str) -> Result<safex_lang::CompiledPattern, Diagnostics> {
    compile(
        &format!("{H}{body}\n"),
        None,
        &Parameters::new(),
        &Options::default(),
    )
}

fn codes(body: &str) -> Vec<Code> {
    run(body).err().map(|e| e.codes()).unwrap_or_default()
}

fn explained(source: &str) -> String {
    explain(source, &Parameters::new(), &Options::default()).expect("parses")
}

// ---- H1 -------------------------------------------------------------------

#[test]
fn h1_errors_survive_any_number_of_warnings() {
    // Every kind of error the language rules report, after many warnings.
    let errors = [
        ("\"ab\" or digit", Code::SetOperand),
        ("digit or from \"z\" to \"a\"", Code::SetOperand),
        ("\"a\" ignoring case or digit", Code::SetOperand),
        ("\"\"", Code::SetOperand),
        ("text up to \"x\", rest of text", Code::UpToNotFollowed),
        (
            "text up to and including one of \"ab\", \"b\"",
            Code::OverlappingStops,
        ),
        ("capture x: \"b\", capture x: \"c\"", Code::CaptureDuplicate),
        ("any number of capture x: \"b\"", Code::CaptureInRepetition),
        ("between 3 and 2 of digit", Code::Bound),
        ("the text of nothing", Code::UnknownName),
        ("the same text as nothing", Code::SameTextAbsent),
    ];
    for count in [1, 63, 64, 65, 300] {
        let warnings = vec!["\"\u{430}\""; count].join(", ");
        for (bad, code) in errors {
            let found = codes(&format!("{warnings}\n    {bad}"));
            assert!(
                found.contains(&code),
                "{count} warnings then {bad}: {found:?}"
            );
        }
    }
}

// ---- H2 -------------------------------------------------------------------

#[test]
fn h2_a_word_in_a_set_is_never_cut_to_its_first_letter() {
    let words = ["\"if\"", "\"ab\"", "\"for\", \"a\"", "\"a\", \"if\""];
    let contexts: [fn(&str) -> String; 9] = [
        |w| format!("letter, except one of {w}"),
        |w| format!("letter except one of {w}"),
        |w| format!("letter or one of {w}"),
        |w| format!("one of {w}"),
        |w| format!("letter, except optional one of {w}"),
        |w| format!("letter, except (one of {w})"),
        |w| format!("letter, except one of {w} or digit"),
        |w| format!("digit, except after one of {w}"),
        |w| format!("digit as a whole word, where word characters are one of {w}"),
    ];
    for word in words {
        for context in contexts {
            let body = context(word);
            // Refused, or, where the words stand alone as words, every member
            // of the list still matters.
            if let Ok(p) = run(&body) {
                assert!(
                    !word.contains("if") || p.is_match("i") != Ok(false),
                    "{body} was lowered as if \"if\" were \"i\""
                );
                panic!("{body} was accepted");
            }
        }
    }
}

// ---- M1 -------------------------------------------------------------------

#[test]
fn m1_a_capture_nested_in_itself_is_a_duplicate_name() {
    for body in [
        "capture x: capture x: \"q\"",
        "capture x: (\"y\", capture x: \"z\")",
        "capture x: optional capture x: \"z\"",
        "capture x: either \"a\" or (capture x: \"z\")",
        "capture x: capture y: capture x: \"q\"",
        "capture x: count of capture x: \"q\"",
    ] {
        let found = codes(body);
        assert!(found.contains(&Code::CaptureDuplicate), "{body}: {found:?}");
        assert!(!found.contains(&Code::Internal), "{body}: {found:?}");
    }
}

// ---- M2 -------------------------------------------------------------------

/// The quoted strings of one line, as written (quotes included).
fn quoted_strings(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut current: Option<String> = None;
    let mut escaped = false;
    for c in line.chars() {
        match &mut current {
            None if c == '"' => current = Some("\"".into()),
            None => {}
            Some(s) => {
                s.push(c);
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    found.extend(current.take());
                }
            }
        }
    }
    assert!(current.is_none(), "an unclosed quote in {line:?}");
    found
}

fn value_of(written: &str) -> String {
    let file = parse(&format!("{H}{written}\n"), &SourceLimits::default())
        .unwrap_or_else(|e| panic!("{written} is not a literal: {e}"));
    match &file.patterns[0].steps[0].kind {
        safex_lang::ast::StepKind::Text(t, _) => t.clone(),
        other => panic!("{written}: {other:?}"),
    }
}

#[test]
fn m2_explain_quotes_every_literal_faithfully() {
    const PIECES: &[&str] = &[
        "a",
        " ",
        "\"",
        "\\",
        ", then ",
        "\n",
        "\t",
        "\u{1b}",
        "\u{202e}",
        "u{202e}",
        "…",
        "https://example.com/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "é",
    ];
    let mut seed = 0x2545_F491_u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for _ in 0..600 {
        let text: String = (0..1 + next(6))
            .map(|_| PIECES[next(PIECES.len())])
            .collect();
        let lit = safex_lang::print::literal(&text);
        for body in [
            lit.clone(),
            format!("optionally wrapped in {lit} and {lit}: digit"),
            format!("text up to and including {lit}"),
            format!("nested {lit} and {lit}, at most 2 deep, containing digit"),
        ] {
            let out = explained(&format!("{H}{body}\n"));
            let reads = out
                .lines()
                .find(|l| l.starts_with("  reads:"))
                .expect("a reading");
            let found = quoted_strings(reads);
            assert!(!found.is_empty(), "{body}: {out}");
            for q in found {
                assert_eq!(value_of(&q), text, "{body}: {reads}");
            }
        }
    }
}

// ---- M3 -------------------------------------------------------------------

#[test]
fn m3_a_literal_cannot_switch_off_the_checks() {
    for literal in [
        "\"the text of \"",
        "\"the text of q\"",
        "\"x the text of y\"",
    ] {
        let source = format!(
            "parameter q\n{H}{literal}\n    at least 1 of \"a\"\n    at least 1 of \"a\"\n"
        );
        let out = explained(&source);
        assert!(!out.contains("deferred"), "{out}");
        assert!(out.contains("SFX-AMBIG-001"), "{out}");
    }
}

// ---- L1 -------------------------------------------------------------------

#[test]
fn l1_a_separator_that_is_never_used_is_still_judged() {
    for count in [
        "exactly 0",
        "exactly 1",
        "at most 0",
        "at most 1",
        "between 0 and 1",
    ] {
        for separator in [
            "capture y: \"b\"",
            "the same text as nothing",
            "nested \"(\" and \")\", at most 2 deep, containing digit",
            "the text of missing",
            "\",\"",
        ] {
            let body = format!("{count} of \"a\", separated by {separator}");
            assert!(run(&body).is_err(), "{body} was accepted");
            let prefix = format!("{count} of (\"a\"), separated by {separator}");
            assert!(run(&prefix).is_err(), "{prefix} was accepted");
        }
    }
}

// ---- L2 -------------------------------------------------------------------

#[test]
fn l2_every_comparison_is_checked_and_an_unchecked_one_is_refused() {
    let splits = "optional spaces, optional spaces, capture q: exactly 2 of letter, \
                  the same text as q";
    let inside = [
        format!("({splits})"),
        format!("optional ({splits})"),
        format!("either:\n        {splits}\n    or:\n        digit"),
        "(optional spaces, optional spaces, capture q: exactly 2 of letter)\n    \
         (\"=\", (the same text as q))"
            .to_owned(),
    ];
    for body in inside {
        let found = codes(&body);
        assert_eq!(found, [Code::SameTextPrefixSplit], "{body}");
    }
    // A repetition the probe cannot see inside is not passed.
    let hidden = "exactly 2 of (any number of \"a\", any number of \"a\"), \
                  capture q: \"b\", the same text as q";
    assert_eq!(codes(hidden), [Code::SameTextPrefixSplit]);
    // Each comparison costs a check, so their number is bounded.
    let many: Vec<String> = (0..40)
        .map(|i| format!("capture q{i}: \"a\", the same text as q{i}"))
        .collect();
    assert_eq!(codes(&many.join("\n    ")), [Code::SameTextPrefixSplit]);
    // A probe that runs out of budget is not passed either.
    let mut options = Options::default();
    options.vm.max_ambiguity_check_steps = 1;
    let e = compile(
        &format!("{H}capture q: \"a\", the same text as q\n"),
        None,
        &Parameters::new(),
        &options,
    )
    .expect_err("refused");
    assert_eq!(e.codes(), [Code::SameTextPrefixSplit]);
}

// ---- L3 -------------------------------------------------------------------

#[test]
fn l3_a_comma_in_a_list_does_not_reset_the_nesting_count() {
    let chains: [fn(usize) -> String; 4] = [
        |k| {
            let c: String = (0..k)
                .map(|i| format!("capture c{i}: one of \"x\", \"y\", except "))
                .collect();
            format!("{c}digit")
        },
        |k| {
            let c = "after a run of the same character, at least 3 long, except ".repeat(k);
            format!("{c}digit")
        },
        |k| {
            let c: String = (0..k)
                .map(|i| format!("capture c{i}: text up to one of \"x\", \"y\", except "))
                .collect();
            format!("{c}digit")
        },
        |k| {
            let c = "after digit as a whole word, where word characters are one of \"x\", \
                     \"y\", except "
                .repeat(k);
            format!("{c}digit")
        },
    ];
    for chain in chains {
        for k in [33, 60, 400] {
            let body = chain(k);
            let e = parse(&format!("{H}{body}\n"), &SourceLimits::default()).expect_err(&body);
            assert_eq!(e.codes(), [Code::TooComplex], "{k}: {e}");
            // The count refused it, not the parser's own backstop.
            assert!(e.0[0].message.contains("nests more than"), "{k}: {e}");
        }
    }
    // Lists and separate steps on one line are not nesting.
    for body in [
        format!("one of {}", vec!["\"a\""; 400].join(", ")),
        vec!["optional one of \"a\", \"b\", \"c\""; 40].join(", "),
        vec!["optional \"a\""; 100].join(", "),
    ] {
        assert!(
            parse(&format!("{H}{body}\n"), &SourceLimits::default()).is_ok(),
            "{body}"
        );
    }
}

// ---- L4 -------------------------------------------------------------------

/// The stack the README promises is enough for this build.
const STACK: usize = if cfg!(debug_assertions) {
    2 * 1024 * 1024
} else {
    256 * 1024
};

#[test]
fn l4_the_documented_stack_is_enough_at_the_deepest_nesting() {
    let readme = include_str!("../README.md");
    assert!(readme.contains("256 KiB") && readme.contains("2 MiB"));
    let n = safex_lang::MAX_NESTING;
    let mut blocks = String::from("pattern p:\n    whole text\n");
    for i in 0..n {
        blocks.push_str(&format!("{}either:\n", "    ".repeat(i + 1)));
    }
    blocks.push_str(&format!("{}digit\n", "    ".repeat(n + 1)));
    for i in (0..n).rev() {
        blocks.push_str(&format!(
            "{}or:\n{}\"a\"\n",
            "    ".repeat(i + 1),
            "    ".repeat(i + 2)
        ));
    }
    let chain = |prefix: &str| format!("{H}{}digit\n", prefix.repeat(n));
    let sources = vec![
        blocks,
        format!("{H}{}digit{}\n", "(".repeat(n), ")".repeat(n)),
        chain("optionally wrapped in \"a\" and \"b\": "),
        chain("optional "),
        chain("exactly 1 of "),
        chain("capture x: "),
        chain("after "),
    ];
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            for source in sources {
                let _ = compile(&source, None, &Parameters::new(), &Options::default());
                let _ = explain(&source, &Parameters::new(), &Options::default());
                if let Ok(f) = parse(&source, &SourceLimits::default()) {
                    let _ = safex_lang::print::file(&f);
                }
            }
        })
        .expect("thread")
        .join()
        .expect("no overflow");
}

// ---- L5 -------------------------------------------------------------------

#[test]
fn l5_blank_rendering_characters_are_refused() {
    for c in [
        '\u{2800}',
        '\u{3164}',
        '\u{ffa0}',
        '\u{115f}',
        '\u{1160}',
        '\u{1d159}',
        '\u{13441}',
        '\u{13442}',
        '\u{16fe4}',
    ] {
        let e = parse(&format!("{H}\"a{c}b\"\n"), &SourceLimits::default())
            .expect_err(&format!("U+{:04X}", u32::from(c)));
        assert_eq!(e.codes(), [Code::LexInvisible], "U+{:04X}", u32::from(c));
    }
    // A space that is not the space: allowed, but pointed out.
    for c in [
        '\u{a0}', '\u{1680}', '\u{2003}', '\u{202f}', '\u{205f}', '\u{3000}',
    ] {
        let p = run(&format!("\"a{c}b\"")).expect("compiles");
        let found: Vec<Code> = p.warnings.iter().map(|d| d.code).collect();
        assert_eq!(found, [Code::LexConfusable], "U+{:04X}", u32::from(c));
    }
}

// ---- L6 -------------------------------------------------------------------

#[test]
fn l6_the_token_ceiling_holds_and_lexing_stops() {
    let generous = SourceLimits {
        max_source_bytes: usize::MAX,
        max_tokens: usize::MAX,
        max_nesting: usize::MAX,
    };
    let steps = "\"a\", ".repeat(60_000);
    let e = parse(&format!("{H}{steps}\"a\"\n"), &generous).expect_err("over the ceiling");
    assert_eq!(e.codes(), [Code::TooComplex]);
    // A lexical error far past the limit is never reached.
    for limits in [generous, SourceLimits::default()] {
        let limits = SourceLimits {
            max_tokens: limits.max_tokens.min(1000),
            max_source_bytes: 1 << 20,
            ..limits
        };
        let source = format!("{H}{}\n    !\n", "\"a\", ".repeat(20_000));
        let e = parse(&source, &limits).expect_err("too many tokens");
        assert_eq!(e.codes(), [Code::TooComplex], "{e}");
        assert!(e.0[0].span.start < 5000, "{:?}", e.0[0].span);
    }
}
