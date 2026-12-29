//! Numbers, percentages and dimensions, after CSS Syntax Level 3, "consume a
//! number" (issues #23332 and #23336):
//!
//! ```text
//! number = -? ( digits ( "." digits )? | "." digits ) ( (e|E) (+|-)? digits )?
//! ```
//!
//! A number followed by `%` is a PERCENTAGE, one followed by a unit is a
//! DIMENSION. The exponent belongs to the number whenever a digit follows the
//! `e` (after an optional sign); otherwise the `e` starts a unit.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used)]

use coding_adventures_css_lexer::try_tokenize_css;
use lexer::token::TokenType;

/// `(kind, text)` for each token.
fn kinds(source: &str) -> Vec<(String, String)> {
    let tokens = try_tokenize_css(source).unwrap_or_else(|e| panic!("{source:?}: {e}"));
    tokens
        .into_iter()
        .filter(|t| t.type_ != TokenType::Eof)
        .map(|t| {
            let kind = t.type_name.unwrap_or_else(|| format!("{:?}", t.type_));
            (kind.to_ascii_uppercase(), t.value)
        })
        .collect()
}

fn check(source: &str, expected: &[(&str, &str)]) {
    let expected: Vec<(String, String)> = expected
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(kinds(source), expected, "{source:?}");
}

#[test]
fn an_exponent_is_part_of_the_number() {
    for number in [
        "1e3", "1E3", "1e+3", "1E+3", "1E-5", "-2.5e-3", ".5e3", "-.5E3", "1e308", "0e0",
    ] {
        check(number, &[("NUMBER", number)]);
    }
}

#[test]
fn an_exponent_number_takes_a_percent_sign_or_a_unit() {
    for percentage in ["1e3%", "1e300%", "-1.5E-2%"] {
        check(percentage, &[("PERCENTAGE", percentage)]);
    }
    for dimension in ["1e3px", "1.5E+3em", "1e3e", "1e3\\9", "2e2é"] {
        check(dimension, &[("DIMENSION", dimension)]);
    }
}

#[test]
fn an_e_without_digits_starts_a_unit() {
    for dimension in ["1e", "1E", "1em", "1ex", "1.5em", ".5ex"] {
        check(dimension, &[("DIMENSION", dimension)]);
    }
    check("1e+", &[("DIMENSION", "1e"), ("PLUS", "+")]);
    check("1e;", &[("DIMENSION", "1e"), ("SEMICOLON", ";")]);
    check("1e.5", &[("DIMENSION", "1e"), ("NUMBER", ".5")]);
}

#[test]
fn plain_numbers_are_unchanged() {
    for number in ["0", "42", "-1", "3.14", ".5", "-.5"] {
        check(number, &[("NUMBER", number)]);
    }
    check("1.", &[("NUMBER", "1"), ("DOT", ".")]);
    check("1..5", &[("NUMBER", "1"), ("DOT", "."), ("NUMBER", ".5")]);
    check("50%", &[("PERCENTAGE", "50%")]);
    check("10px", &[("DIMENSION", "10px")]);
}

/// A long digit run, with every ending, stays one token. The number part of the
/// pattern splits an input only one way, so this is linear (CWE-1333).
#[test]
fn cwe_1333_long_digit_runs_are_one_token() {
    let digits = "1".repeat(200_000);
    for (ending, kind) in [("", "NUMBER"), ("%", "PERCENTAGE"), ("px", "DIMENSION")] {
        for head in [digits.clone(), format!("{digits}.{digits}e+{digits}")] {
            let source = format!("{head}{ending}");
            check(&source, &[(kind, &source)]);
        }
    }
}
