//! Regression tests for four edge cases of argv handling.
//!
//! Each was found while moving a real program onto this library, and each one
//! let a command do something other than what the user asked, or let what the
//! user typed act on their terminal.

use std::io::{self, Write};

use cli_builder::types::ParserOutput;
use cli_builder::{load_spec_from_str, CliBuilderError, ParseError, Parser};

const SPEC: &str = r#"{
    "cli_builder_spec_version": "1.0",
    "name": "tool",
    "description": "test tool",
    "version": "1.0.0",
    "flags": [
        {"id":"schema","long":"schema","description":"s","type":"string","required":true},
        {"id":"graph","short":"g","long":"graph","description":"g","type":"string"},
        {"id":"verbose","short":"v","long":"verbose","description":"v","type":"boolean"},
        {"id":"quiet","short":"q","long":"quiet","description":"q","type":"count"},
        {"id":"color","long":"color","description":"c","type":"enum",
         "enum_values":["auto","always"],"default_when_present":"always"}
    ]
}"#;

fn parse(spec: &str, args: &[&str]) -> Result<ParserOutput, CliBuilderError> {
    let parser = Parser::new(load_spec_from_str(spec).unwrap());
    let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    parser.parse(&argv)
}

fn errors(spec: &str, args: &[&str]) -> Vec<ParseError> {
    match parse(spec, args) {
        Err(CliBuilderError::ParseErrors(e)) => e.errors,
        other => panic!("{args:?}: expected parse errors, got {other:?}"),
    }
}

/// `(error_type, message)` pairs: exact, so an extra error fails the test.
fn kinds(args: &[&str]) -> Vec<(String, String)> {
    errors(SPEC, args)
        .into_iter()
        .map(|e| (e.error_type, e.message))
        .collect()
}

fn one(kind: &str, message: &str) -> Vec<(String, String)> {
    vec![(kind.to_string(), message.to_string())]
}

// --- 1. a value-taking flag at the end of argv -----------------------------

#[test]
fn trailing_flag_without_a_value_is_an_error() {
    let wanted = one("missing_value", "--graph needs a value");
    assert_eq!(kinds(&["tool", "--schema", "s", "--graph"]), wanted);
    assert_eq!(kinds(&["tool", "--schema", "s", "-g"]), wanted);
    assert_eq!(kinds(&["tool", "--schema", "s", "-vg"]), wanted);
    // Also when the flag was already given once.
    assert_eq!(
        kinds(&["tool", "--schema", "s", "--graph", "g", "--graph"]),
        wanted
    );
}

#[test]
fn trailing_required_flag_says_needs_a_value_not_required() {
    assert_eq!(
        kinds(&["tool", "--schema"]),
        one("missing_value", "--schema needs a value")
    );
}

// --- 2. a value attached to a flag that takes none --------------------------

#[test]
fn value_on_builtin_boolean_or_count_flag_is_an_error() {
    for (arg, name) in [
        ("--help=true", "help"),
        ("--help=false", "help"),
        ("--help=", "help"),
        ("--version=1", "version"),
        ("--verbose=false", "verbose"),
        ("--quiet=3", "quiet"),
    ] {
        assert_eq!(
            kinds(&["tool", "--schema", "s", arg]),
            one(
                "unexpected_value",
                &format!("--{name} does not take a value")
            ),
            "{arg}"
        );
    }
}

#[test]
fn optional_value_enum_still_accepts_an_attached_value() {
    assert!(parse(SPEC, &["tool", "--schema", "s", "--color=auto"]).is_ok());
}

#[test]
fn value_on_help_is_rejected_when_a_user_flag_owns_dash_h() {
    // Here `-h` belongs to the user, which removes the builtin help entry from
    // the active flag set; `--help` still works, so `--help=x` must be refused.
    let spec = r#"{
        "cli_builder_spec_version": "1.0", "name": "ls", "description": "d",
        "flags": [{"id":"human","short":"h","description":"h","type":"boolean"}]
    }"#;
    assert_eq!(
        errors(spec, &["ls", "--help=true"])[0].error_type,
        "unexpected_value"
    );
    assert!(matches!(
        parse(spec, &["ls", "--help"]),
        Ok(ParserOutput::Help(_))
    ));
}

// --- 3. writing to a reader that has gone -----------------------------------

/// A writer that always fails with the given kind of error.
struct Failing(io::ErrorKind);

impl Write for Failing {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(self.0.into())
    }
    fn flush(&mut self) -> io::Result<()> {
        Err(self.0.into())
    }
}

/// Accepts the bytes and only fails when asked to flush, like a buffered pipe.
struct FailsOnFlush;

impl Write for FailsOnFlush {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

#[test]
fn write_output_reports_a_status_instead_of_panicking() {
    use cli_builder::{write_output, OUTPUT_FAILED, OUTPUT_OK};
    let mut out = Vec::new();
    assert_eq!(write_output(&mut out, "help\n"), OUTPUT_OK);
    assert_eq!(out, b"help\n");
    let mut gone = Failing(io::ErrorKind::BrokenPipe);
    assert_eq!(write_output(&mut gone, "x"), OUTPUT_OK);
    let mut denied = Failing(io::ErrorKind::PermissionDenied);
    assert_eq!(write_output(&mut denied, "x"), OUTPUT_FAILED);
    assert_eq!(write_output(&mut FailsOnFlush, "x"), OUTPUT_FAILED);
}

// --- 4. control characters in echoed input ----------------------------------

/// One character from each class a terminal would act on.
const HOSTILE: &str = "a\u{1b}\r\n\u{7f}\u{9b}\u{202e}\u{2066}z";

fn assert_printable(e: &ParseError) {
    let shown = format!("{}{}", e.message, e.suggestion.clone().unwrap_or_default());
    for bad in HOSTILE.chars().filter(|c| !c.is_ascii_alphabetic()) {
        assert!(!shown.contains(bad), "{bad:?} leaked into {shown:?}");
    }
}

#[test]
fn echoed_input_is_escaped_in_every_error_path() {
    let long = format!("--{HOSTILE}");
    let inline = format!("--{HOSTILE}=1");
    let short = "-\u{1b}".to_string();
    let stacked = "-v\u{9b}".to_string();
    let bad_enum = format!("--color={HOSTILE}");
    for arg in [long, inline, short, stacked, HOSTILE.to_string(), bad_enum] {
        let found = errors(SPEC, &["tool", "--schema", "s", &arg]);
        assert!(!found.is_empty());
        found.iter().for_each(assert_printable);
    }
    let unknown = errors(SPEC, &["tool", "--schema", "s", "--a\u{1b}z"]);
    assert_eq!(unknown[0].message, "Unknown flag '--a\\u{1b}z'");
}

// --- 5. builtin help inside a stack of short flags ---------------------------

/// Commands with global flags, so that routing has something to get wrong.
const GIT: &str = r#"{
    "cli_builder_spec_version": "1.0", "name": "git", "description": "d",
    "global_flags": [
        {"id":"out","short":"o","long":"out","description":"o","type":"string"},
        {"id":"force","short":"f","long":"force","description":"f","type":"boolean"}
    ],
    "commands": [
        {"id":"rm","name":"rm","description":"d","arguments":[
            {"id":"file","name":"FILE","description":"d","type":"string",
             "required":false,"variadic":true,"variadic_min":0}]},
        {"id":"push","name":"push","description":"d","flags":[
            {"id":"msg","long":"msg","description":"m","type":"string"}]},
        {"id":"commit","name":"commit","description":"d","flags":[
            {"id":"msg","long":"msg","description":"m","type":"string"}]}
    ]
}"#;

#[test]
fn help_inside_a_short_stack_shows_help_and_runs_nothing() {
    for args in [
        &["git", "rm", "-fh", "x"][..],
        &["git", "rm", "-hf", "x"],
        &["git", "-fh", "rm", "x"],
    ] {
        assert!(
            matches!(parse(GIT, args), Ok(ParserOutput::Help(_))),
            "{args:?}"
        );
    }
}

// --- 6. a flag's value that happens to be a command's name -------------------

fn parsed(spec: &str, args: &[&str]) -> cli_builder::ParseResult {
    match parse(spec, args) {
        Ok(ParserOutput::Parse(r)) => r,
        other => panic!("{args:?}: expected a parse, got {other:?}"),
    }
}

#[test]
fn a_flag_value_is_never_taken_for_a_command() {
    for args in [
        &["git", "--out", "rm", "a"][..],
        &["git", "-o", "rm", "a"],
        &["git", "-fo", "rm", "a"],
    ] {
        // No command was typed, so `rm` must not run. The root takes no
        // positional arguments, so `a` is reported.
        let found = errors(GIT, args);
        assert_eq!(found[0].error_type, "too_many_arguments", "{args:?}");
        assert_eq!(found[0].context, ["git"], "{args:?}");
    }
    let r = parsed(GIT, &["git", "--out", "rm", "rm", "a"]);
    assert_eq!(r.command_path, ["git", "rm"]);
    assert_eq!(r.flags["out"], "rm");
    assert_eq!(r.arguments["file"], serde_json::json!(["a"]));
}

#[test]
fn a_command_name_cannot_be_skipped_over_to_find_a_value() {
    // `--msg` belongs to the commands, so before one is named it is not known
    // to take a value. The value is missing; it is not the word after `push`.
    let found = errors(GIT, &["git", "--msg", "push", "commit"]);
    assert_eq!(found[0].error_type, "missing_value");
    assert_eq!(found[0].message, "--msg needs a value");
}

// --- 7. opting a boolean flag into `=true` / `=false` -----------------------

#[test]
fn a_boolean_flag_takes_a_value_only_when_the_spec_says_so() {
    let spec = r#"{
        "cli_builder_spec_version": "1.0", "name": "cc", "description": "d",
        "flags": [{"id":"strict","long":"strict","description":"s","type":"boolean",
                   "default":true,"accepts_boolean_value":true}]
    }"#;
    assert_eq!(
        parsed(spec, &["cc", "--strict=false"]).flags["strict"],
        false
    );
    assert_eq!(parsed(spec, &["cc", "--strict=true"]).flags["strict"], true);
    assert_eq!(parsed(spec, &["cc", "--strict"]).flags["strict"], true);
    let bad = errors(spec, &["cc", "--strict=maybe"]);
    assert_eq!(bad[0].error_type, "invalid_value");
    // The opt-in never reaches the builtins.
    let help = errors(spec, &["cc", "--help=false"]);
    assert_eq!(help[0].error_type, "unexpected_value");
}

#[test]
fn opting_in_a_flag_that_is_not_boolean_is_a_spec_error() {
    let spec = r#"{
        "cli_builder_spec_version": "1.0", "name": "cc", "description": "d",
        "flags": [{"id":"n","long":"n","description":"n","type":"count",
                   "accepts_boolean_value":true}]
    }"#;
    assert!(matches!(
        load_spec_from_str(spec),
        Err(CliBuilderError::SpecError(_))
    ));
}
