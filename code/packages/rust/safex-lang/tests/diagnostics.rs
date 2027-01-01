//! Every diagnostic code, each triggered by source, with a check that its span
//! lands where the problem is.

use safex_lang::{compile, explain, Code, Diagnostic, Options, Parameters, Severity};
use std::collections::BTreeSet;

/// A whole-text pattern with one step per line of `body`.
fn pattern(body: &str) -> String {
    let lines: Vec<String> = body.split('\n').map(|l| format!("    {l}\n")).collect();
    format!("pattern p:\n    whole text\n{}", lines.concat())
}

struct Case {
    code: Code,
    source: String,
    /// The diagnostic's span must start where this text first appears.
    at: &'static str,
    options: Options,
    parameters: Parameters,
}

fn case(code: Code, source: String, at: &'static str) -> Case {
    Case {
        code,
        source,
        at,
        options: Options::default(),
        parameters: Parameters::new(),
    }
}

impl Case {
    fn with(mut self, change: impl FnOnce(&mut Options)) -> Self {
        change(&mut self.options);
        self
    }

    fn value(mut self, name: &str, value: &str) -> Self {
        self.parameters.insert(name.into(), value.into());
        self
    }

    /// Errors and warnings alike.
    fn run(&self) -> Vec<Diagnostic> {
        match compile(&self.source, None, &self.parameters, &self.options) {
            Ok(p) => p.warnings,
            Err(e) => e.0,
        }
    }
}

fn cases() -> Vec<Case> {
    let p = pattern;
    let parameterised = "parameter sep\npattern p:\n    whole text\n    the text of sep\n";
    vec![
        case(Code::LexCharacter, p("\"abc"), "\"abc"),
        case(Code::LexCharacter, p("digits ! "), "!"),
        case(Code::LexInvisible, p("\"a\u{202E}b\""), "\u{202E}"),
        case(Code::LexEscape, p("\"a\\qb\""), "\\q"),
        case(Code::LexByteOrderMark, format!("\u{FEFF}{}", p("digits")), "\u{FEFF}"),
        case(
            Code::LexIndentation,
            "pattern p:\n\twhole text\n".into(),
            "\t",
        ),
        case(Code::LexControl, p("\"a\u{0}\""), "\u{0}"),
        case(Code::LexConfusable, p("\"p\u{430}y\""), "\"p"),
        case(Code::Syntax, p("\"a\" \"b\""), "\"b\""),
        case(Code::ReservedName, p("capture text: digits"), "text: "),
        case(
            Code::DuplicateName,
            format!("{}{}", p("digits"), p("letters")),
            "p:\n    whole text\n    letters",
        ),
        case(Code::UnknownName, p("the text of nothing"), "nothing"),
        case(Code::SetOperand, p("one of \"ab\""), "one of"),
        case(Code::SetOperand, p("from \"z\" to \"a\""), "from"),
        case(Code::SetOperand, p("digit except digit"), "digit except"),
        case(Code::Bound, p("between 3 and 2 of digit"), "between"),
        case(Code::ScopeMissing, "pattern p:\n    digits\n".into(), "p:"),
        case(
            Code::CaptureDuplicate,
            p("capture x: digits\ncapture x: letters"),
            "x: letters",
        ),
        case(
            Code::CaptureInRepetition,
            p("any number of capture x: digit"),
            "x: digit",
        ),
        case(Code::AmbiguousSteps, p("capture x: optional \"a\"\ncapture y: optional \"a\""), "\"a\""),
        case(Code::AmbiguousChoice, p("either digits or \"1\""), "digits"),
        case(
            Code::AmbiguousRepetition,
            p("optional capture x: optional \"a\""),
            "optional",
        ),
        case(
            Code::AmbiguousSeparator,
            p("letters, repeated, separated by \",\"\ncapture y: optional \",x\""),
            "\",\"",
        ),
        case(Code::AmbiguousStepsW, p("optional spaces\nspaces"), "spaces"),
        case(Code::AmbiguousRepetitionW, p("any number of digits"), "digits"),
        // A list the look-ahead keeps to one item. The check for harmless
        // splits sets the look-ahead aside, so it says "may".
        case(
            Code::AmbiguousSeparatorW,
            p("(letters, before \".\"), repeated, separated by optional \";\"\n\".\""),
            "letters",
        ),
        case(Code::WarningsNotAnalysed, p("\"a\"\n\"b\"\n\"c\""), "p:")
            .with(|o| o.vm.max_capture_slots = 2),
        case(
            Code::SameTextInSearch,
            "pattern p:\n    anywhere in the text\n    capture q: \"a\"\n    the same text as q\n".into(),
            "the same",
        ),
        case(
            Code::OverlappingStops,
            p("text up to and including one of \"ab\", \"b\""),
            "text up",
        ),
        case(
            Code::SameTextUnbounded,
            p("capture q: digits\n\"=\"\nthe same text as q"),
            "q\n",
        ),
        case(
            Code::SameTextPrefixSplit,
            p("optional spaces\noptional spaces\ncapture q: exactly 2 of letter\nthe same text as q"),
            "the same",
        ),
        case(
            Code::SameTextTrimmed,
            p("capture q: exactly 2 of digit, trimmed\nthe same text as q"),
            "q\n",
        ),
        case(
            Code::SameTextAbsent,
            p("optional capture q: \"a\"\nthe same text as q"),
            "q\n",
        ),
        case(Code::SameTextAbsent, p("the same q"), "q\n"),
        case(Code::UpToNotFollowed, p("text up to \";\"\n\"x\""), "text up"),
        case(Code::ParameterMissing, parameterised.into(), "the text"),
        case(Code::ParameterTooLong, parameterised.into(), "sep\n")
            .with(|o| o.max_parameter_bytes = 2)
            .value("sep", "abc"),
        case(Code::ParameterUnknown, p("digits"), "pattern").value("other", "x"),
        case(Code::ParameterCount, parameterised.into(), "parameter")
            .with(|o| o.max_parameters = 0)
            .value("sep", "x"),
        case(Code::ParameterNameTooLong, p("digits"), "pattern")
            .with(|o| o.max_parameter_name_bytes = 1)
            .value("long", "x"),
        case(Code::NotYetSupported, p("a run of the same character, at least 3 long"), "a run"),
        case(Code::SourceTooLarge, p("digits"), "pattern")
            .with(|o| o.source.max_source_bytes = 2),
        case(Code::TooComplex, p("digits"), "text").with(|o| o.source.max_tokens = 6),
        case(Code::RepeatLimit, p("exactly 200000 of digit"), "exactly"),
        case(Code::RepeatLimit, p("exactly 99999999999 of digit"), "99999999999"),
        case(Code::CompileLimit, p("exactly 3 of digit"), "digit").with(|o| o.vm.max_ast_nodes = 0),
        case(Code::WorkspaceLimit, p("digits"), "p:").with(|o| o.vm.max_vm_workspace_bytes = 16),
        case(Code::AmbiguityCheckLimit, p("digits"), "p:")
            .with(|o| o.vm.max_ambiguity_check_steps = 1),
        case(Code::Placement, p("after capture q: \"a\""), "after"),
    ]
}

/// Codes a `compile` call never returns, with where they are tested.
const ELSEWHERE: [Code; 15] = [
    // Snippets and modules: `tests/modules.rs` triggers each.
    Code::SnippetCycle,
    Code::SnippetArguments,
    Code::ExpansionLimit,
    Code::ReservedSnippetName,
    Code::FormalApplied,
    Code::ModuleName,
    Code::ImportCycle,
    Code::NameCollision,
    Code::LockMismatch,
    Code::ModuleLimit,
    Code::Loader,
    Code::LanguageVersion,
    // `explain` only: `line_separator_warning`.
    Code::LineSeparatorInRest,
    // A call, not a compilation: `operation_not_allowed`.
    Code::OperationNotAllowed,
    // A compiler bug; no source is meant to reach it.
    Code::Internal,
];

#[test]
fn every_code_is_triggered_at_its_span() {
    let mut seen = BTreeSet::new();
    let mut misplaced = Vec::new();
    for c in cases() {
        let found = c.run();
        let Some(d) = found.iter().find(|d| d.code == c.code) else {
            panic!("{:?} not produced by {:?}: {found:?}", c.code, c.source);
        };
        let at = c
            .source
            .find(c.at)
            .unwrap_or_else(|| panic!("no {:?} in {:?}", c.at, c.source));
        // Two codes are reported at a place of their own.
        match c.code {
            Code::SourceTooLarge => assert_eq!(d.span.start, 2),
            Code::ParameterUnknown => assert_eq!(d.span.start, 0),
            _ if d.span.start != at => misplaced.push(format!(
                "{:?} in {:?}: at {:?}, wanted {at}",
                c.code, c.source, d.span
            )),
            _ => {}
        }
        assert!(d.span.end >= d.span.start && d.span.end <= c.source.len());
        assert!(d.render(&c.source).contains(c.code.as_str()));
        seen.insert(c.code);
    }
    assert!(misplaced.is_empty(), "{}", misplaced.join("\n"));
    let missing: Vec<_> = Code::ALL
        .iter()
        .filter(|c| !seen.contains(c) && !ELSEWHERE.contains(c))
        .collect();
    assert!(missing.is_empty(), "no test triggers {missing:?}");
}

#[test]
fn warnings_do_not_block_and_errors_do() {
    for c in cases() {
        let compiled = compile(&c.source, None, &c.parameters, &c.options);
        assert_eq!(
            compiled.is_ok(),
            c.code.severity() == Severity::Warning,
            "{:?} {:?}",
            c.code,
            c.source
        );
    }
}

#[test]
fn operation_not_allowed() {
    let source = pattern("digits");
    let compiled = compile(&source, None, &Parameters::new(), &Options::default()).unwrap();
    for error in [
        compiled.find_all("1").unwrap_err(),
        compiled.split("1").map(|_| ()).unwrap_err(),
        compiled.replace("1", "x").map(|_| ()).unwrap_err(),
    ] {
        let safex_lang::OperationError::Refused(d) = error else {
            panic!("{error:?}");
        };
        assert_eq!(d.code, Code::OperationNotAllowed);
        assert_eq!(d.span.start, source.find("p:").unwrap());
    }
}

#[test]
fn line_separator_warning() {
    let source = "pattern p:\n    each line\n    \"#\"\n    capture v: rest of line\n";
    let text = explain(source, &Parameters::new(), &Options::default()).unwrap();
    assert!(text.contains("warning[SFX-CAP-003-W]"), "{text}");
    assert!(text.contains("4:16"), "{text}");
    // Without a capture there is nothing to warn about.
    let text = explain(
        &pattern("rest of line"),
        &Parameters::new(),
        &Options::default(),
    )
    .unwrap();
    assert!(!text.contains("SFX-CAP-003-W"), "{text}");
}

#[test]
fn an_ambiguity_names_both_steps_and_a_witness() {
    let source = pattern("capture x: letters\ncapture y: any number of letter");
    let e = compile(&source, None, &Parameters::new(), &Options::default()).unwrap_err();
    let d = &e.0[0];
    assert_eq!(d.code, Code::AmbiguousSteps);
    assert_eq!(d.related.len(), 1);
    assert_ne!(d.related[0].0, d.span);
    let help = d.help.as_deref().unwrap();
    assert!(help.contains("x = ") && help.contains("y = "), "{help}");
}

#[test]
fn echoed_text_is_escaped() {
    // An escape sequence for the terminal, a bidi override and a zero-width
    // space, all written legally as escapes, then forced into a message.
    let source = pattern("either \"\\u{1b}\\u{202e}\\u{200b}\" or \"\\u{1b}\\u{202e}\\u{200b}\"");
    let e = compile(&source, None, &Parameters::new(), &Options::default()).unwrap_err();
    let shown = e.0[0].render(&source);
    assert!(
        !shown.contains(['\u{1b}', '\u{202e}', '\u{200b}']),
        "{shown:?}"
    );
    assert!(shown.contains("\\u{202e}"), "{shown}");
}

#[test]
fn every_construct_the_vm_lacks_says_so() {
    for body in [
        "capture q: \"a\"\nthe same text as q",
        "nested \"/*\" and \"*/\", at most 3 deep, containing digits",
        "nested \"(\" and \")\", at most 3 deep, containing \"ab\"",
        "capture q: one of \"a\", \"b\"\nthe same q",
        "capture q: count of \"#\"\nthe same count of \"#\" as q",
        "capture q: count of \"#\"\nat least as many \"#\" as q",
        "a run of the same character, at least 2 long",
        "all of:\n    digits\n    letters",
        "letters, except \"if\"",
        "letters, except one of \"if\", \"for\"",
        "capture q: digits, trimmed",
        "\"k\" ignoring case (Unicode)",
        "text up to and including a line starting with \"x\"",
        "optionally wrapped in \"<\" and \">\": capture q: digits",
    ] {
        let source = pattern(body);
        let e = compile(&source, None, &Parameters::new(), &Options::default()).unwrap_err();
        assert_eq!(e.codes(), [Code::NotYetSupported], "{body}: {e}");
    }
    let source = "pattern p:\n    each line (Unicode line breaks)\n    digits\n";
    let e = compile(source, None, &Parameters::new(), &Options::default()).unwrap_err();
    assert_eq!(e.codes(), [Code::NotYetSupported]);
}

/// Each capture inside a repetition is reported by name, so that two findings
/// are never the same line.
#[test]
fn a_capture_in_a_repetition_is_named() {
    let source = "pattern p:\n    whole text\n    \
        (capture local: letters, \"@\", capture domain: letters), repeated, separated by \",\"\n";
    let found =
        compile(source, None, &Parameters::new(), &Options::default()).expect_err("refused");
    let lines: Vec<String> = found.0.iter().map(ToString::to_string).collect();
    assert_eq!(found.codes(), [Code::CaptureInRepetition; 2]);
    assert!(lines[0].contains("\"local\""), "{lines:?}");
    assert!(lines[1].contains("\"domain\""), "{lines:?}");
}
