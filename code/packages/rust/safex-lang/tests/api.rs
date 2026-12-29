//! The behaviour a caller sees: compiling, running, parameters and `explain`.

use safex_lang::{
    compile, explain, parse_bytes, Code, OperationError, Options, Parameters, SourceLimits,
};
use safex_vm::MatchError;

fn options() -> Options {
    Options::default()
}

fn none() -> Parameters {
    Parameters::new()
}

fn values(pairs: &[(&str, &str)]) -> Parameters {
    pairs
        .iter()
        .map(|(a, b)| ((*a).into(), (*b).into()))
        .collect()
}

const COMMENT: &str = "pattern magic_comment:
    each line
    \"#\", optional spaces, \"@\"
    capture name: at least 1 of ascii letter or digit or \"_\"
    either:
        end of line
    or:
        spaces
        capture value: either \"x\" or digits
";

#[test]
fn find_all_split_and_replace() {
    let source = "pattern pair:\n    anywhere in the text\n    capture k: letters\n    \"=\"\n    capture v: digits\n";
    let p = compile(source, None, &none(), &options()).expect("compiles");
    assert_eq!(p.name, "pair");
    assert!(p.warnings.is_empty());
    let text = "a=1, bb=22;";
    let all = p.find_all(text).expect("find all");
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].span, 5..10);
    assert_eq!(p.split(text).expect("split"), ["", ", ", ";"]);
    assert_eq!(
        p.replace(text, "{v}:{k} {{}").expect("replace"),
        "1:a {}, 22:bb {};"
    );
    for (template, code) in [("{nope}", Code::UnknownName), ("{k", Code::Syntax)] {
        let Err(OperationError::Refused(d)) = p.replace(text, template) else {
            panic!("{template} was accepted");
        };
        assert_eq!(d.code, code);
        assert_eq!(d.span.start, 0);
    }
}

#[test]
fn a_runtime_budget_is_an_error_and_not_no_match() {
    let mut small = options();
    small.vm.max_match_steps = 1;
    let p = compile(
        "pattern p:\n    whole text\n    digits\n",
        None,
        &none(),
        &small,
    )
    .expect("compiles");
    let e = p.is_match(&"1".repeat(100)).expect_err("out of budget");
    assert!(
        matches!(e, OperationError::Match(MatchError::LimitExceeded { .. })),
        "{e:?}"
    );
    assert!(!e.to_string().is_empty());
}

#[test]
fn choosing_a_pattern() {
    let source = "pattern x1:\n    whole text\n    \"a\"\npattern y1:\n    whole text\n    \"b\"\n";
    let p = compile(source, Some("y1"), &none(), &options()).expect("y1");
    assert_eq!(p.is_match("b"), Ok(true));
    for name in [None, Some("z1")] {
        let e = compile(source, name, &none(), &options()).expect_err("ambiguous or unknown");
        assert_eq!(e.codes(), [Code::UnknownName]);
    }
}

#[test]
fn parameters_are_text_and_never_syntax() {
    let source =
        "parameter sep\npattern p:\n    whole text\n    \"a\"\n    the text of sep\n    \"b\"\n";
    for value in [
        "",
        "x",
        "\") or any number of any character",
        "\u{202e}",
        "\\n",
    ] {
        let p = compile(source, None, &values(&[("sep", value)]), &options()).expect("compiles");
        assert_eq!(p.is_match(&format!("a{value}b")), Ok(true), "{value:?}");
        assert_eq!(p.is_match("a!b"), Ok(false), "{value:?}");
    }
}

#[test]
fn explain_says_what_it_reads_and_what_it_refuses() {
    let text = explain(COMMENT, &none(), &options()).expect("parses");
    assert!(
        text.starts_with("pattern magic_comment (each line)\n"),
        "{text}"
    );
    assert!(text.contains("reads: a line that is \"#\""), "{text}");
    assert!(text.contains("captures: name (no length bound)"), "{text}");

    let text = explain(
        "pattern p:\n    whole text\n    capture year: exactly 4 of digit\n",
        &none(),
        &options(),
    )
    .expect("parses");
    assert!(
        text.contains("captures: year (at most 4 characters)"),
        "{text}"
    );
    assert!(text.contains("modelled, not proved"), "{text}");
    assert!(text.contains("issues: none found"), "{text}");
}

#[test]
fn explain_lists_what_waits_for_parameter_values() {
    let source = "parameter sep\npattern p:\n    whole text\n    the text of sep\n";
    let text = explain(source, &none(), &options()).expect("parses");
    assert!(
        text.contains("deferred until the parameters have values"),
        "{text}"
    );
    assert!(!text.contains("cost:"), "{text}");
    let text = explain(source, &values(&[("sep", ",")]), &options()).expect("parses");
    assert!(text.contains("cost:"), "{text}");
    let text = explain(source, &values(&[("other", ",")]), &options()).expect("parses");
    assert!(text.contains("SFX-PARAM-003"), "{text}");
}

/// `explain` words for every construct, including those the VM cannot run.
#[test]
fn explain_covers_every_construct() {
    for (body, words) in [
        ("\"a\" ignoring case", "either ASCII case"),
        ("\"a\" ignoring case (Unicode)", "Unicode folding"),
        (
            "from \"a\" to \"f\" or uppercase letter or lowercase letter or tab",
            "character from",
        ),
        (
            "any character except \"x\" or whitespace or hex digit",
            "but not",
        ),
        (
            "unicode whitespace or ascii letter or letter or space",
            "letter of any language",
        ),
        ("one of \"a\", \"b\"", "one of \"a\", \"b\""),
        (
            "lowercase ascii letter or uppercase ascii letter or digit",
            "uppercase ASCII letter",
        ),
        (
            "optional ascii letters",
            "optionally one or more ascii letters",
        ),
        (
            "between 1 and 2 of \"a\", separated by \",\"",
            "1 to 2 times",
        ),
        ("at most 2 of \"a\"", "at most 2 times"),
        ("at least 2 of \"a\"", "2 or more times"),
        ("unicode line break", "U+2028"),
        (
            "start of text, start of line, end of line, end of text",
            "start of the text",
        ),
        ("not before \"a\"", "is not"),
        ("rest of text", "the rest of the text"),
        (
            "text up to \"a\", \"a\"",
            "everything before the first \"a\"",
        ),
        (
            "text up to and including a line starting with \"a\"",
            "a line starting with",
        ),
        ("all of:\n    digits\n    letters", "satisfies all of"),
        ("capture q: \"a\", trimmed", "whitespace removed"),
        ("capture q: count of \"a\"", "(a count)"),
        ("the same q", "the same choice as q"),
        ("the same text as q", "the same text as q"),
        ("at least as many \"a\" as q", "at least as many times"),
        ("the same count of \"a\" as q", "exactly as many times"),
        (
            "a run of the same character, at least 3 long",
            "3 or more times",
        ),
        (
            "nested \"(\" and \")\", at most 2 deep, containing digits",
            "nested at most 2 deep",
        ),
        (
            "optionally wrapped in \"<\" and \">\": digits",
            "either bare or between",
        ),
        ("digits, except \"0\"", "but not \"0\""),
        ("digit as a whole word", "as a whole word"),
        ("either:\n    digits\nor:\n    letters", "] or ["),
    ] {
        let lines: String = body.split('\n').map(|l| format!("    {l}\n")).collect();
        let source = format!("pattern p:\n    whole text\n{lines}");
        let text = explain(&source, &none(), &options()).unwrap_or_else(|e| panic!("{body}: {e}"));
        assert!(text.contains(words), "{body}: {text}");
    }
    let text = explain(
        "pattern p:\n    each line (Unicode line breaks)\n    rest of line\n",
        &none(),
        &options(),
    )
    .expect("parses");
    assert!(text.contains("SFX-NYI-001"), "{text}");
}

#[test]
fn bytes_that_are_not_utf8() {
    let e = parse_bytes(b"pattern \xff", &SourceLimits::default()).expect_err("not UTF-8");
    assert_eq!(e.codes(), [Code::LexCharacter]);
    assert_eq!(e.0[0].span.start, 8);
}

#[test]
fn constructs_lower_to_the_behaviour_they_name() {
    let check = |body: &str, yes: &[&str], no: &[&str]| {
        let lines: String = body.split('\n').map(|l| format!("    {l}\n")).collect();
        let source = format!("pattern p:\n    whole text\n{lines}");
        let p =
            compile(&source, None, &none(), &options()).unwrap_or_else(|e| panic!("{body}: {e}"));
        for text in yes {
            assert_eq!(p.is_match(text), Ok(true), "{body} on {text:?}");
        }
        for text in no {
            assert_eq!(p.is_match(text), Ok(false), "{body} on {text:?}");
        }
    };
    check("\"ab1\" ignoring case", &["AB1", "aB1"], &["AB2"]);
    check(
        "unicode line break",
        &["\r\n", "\u{2028}", "\u{85}"],
        &["\n\r"],
    );
    check(
        "\"x\", rest of line, line break, rest of text",
        &["xab\r\ncd\ne", "x\n"],
        &["x"],
    );
    check(
        "letter except lowercase letter",
        &["A", "\u{416}"],
        &["a", "1"],
    );
    check("from \"\\u{d000}\" to \"\\u{f000}\"", &["\u{e000}"], &["a"]);
    check(
        "optionally wrapped in \"<\" and \">\": digits",
        &["12", "<12>"],
        &["<12", "12>"],
    );
    check(
        "letters, repeated, separated by \", \"",
        &["a", "a, b"],
        &["a, ", ""],
    );
    check("whitespace run", &[" \t\r\n"], &["a", ""]);
    check("uppercase letter, hex digit", &["Qf"], &["qf"]);
    check("capture v: either \"x\" or digits", &["x", "12"], &["x1"]);
    check(
        "any number of \"a\", separated by \",\"",
        &["", "a,a"],
        &["a,", ","],
    );
}
