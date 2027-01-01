//! `utf8_args` collects converted arguments and reports the first failure.
//!
//! The raw-argument mapping lives with each binary (it names operating-system
//! types this crate does not declare), so these tests feed already-converted
//! values: text, or the position and lossy text of a rejected argument.

use cli_builder::{utf8_args, CliBuilderError};

fn text(value: &str) -> Result<String, (usize, String)> {
    Ok(value.to_owned())
}

fn rejected(position: usize, lossy: &str) -> Result<String, (usize, String)> {
    Err((position, lossy.to_owned()))
}

#[test]
fn text_arguments_pass_through_unchanged() {
    let args = [text("prog"), text("héllo"), text("")];
    assert_eq!(utf8_args(args).unwrap(), ["prog", "héllo", ""]);
}

#[test]
fn an_invalid_argument_is_a_parse_error_naming_its_position() {
    let args = [text("prog"), rejected(1, "a\u{fffd}\u{1b}")];
    let Err(CliBuilderError::ParseErrors(errors)) = utf8_args(args) else {
        panic!("expected parse errors");
    };
    assert_eq!(errors.errors.len(), 1);
    assert_eq!(errors.errors[0].error_type, "invalid_utf8");
    assert_eq!(
        errors.errors[0].message,
        "Argument 1 is not valid UTF-8: 'a\u{fffd}\\u{1b}'"
    );
}

#[test]
fn the_first_invalid_argument_wins() {
    let args = [
        text("prog"),
        rejected(1, "a\u{fffd}"),
        rejected(2, "b\u{fffd}"),
    ];
    let Err(CliBuilderError::ParseErrors(errors)) = utf8_args(args) else {
        panic!("expected parse errors");
    };
    assert_eq!(errors.errors.len(), 1);
    assert_eq!(
        errors.errors[0].message,
        "Argument 1 is not valid UTF-8: 'a\u{fffd}'"
    );
}

#[test]
fn no_arguments_collects_to_no_arguments() {
    let args: Vec<Result<String, (usize, String)>> = Vec::new();
    assert!(utf8_args(args).unwrap().is_empty());
}
