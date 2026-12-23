//! # Tier 1: the named sets and set operators of SAFEX20 §4.4
//!
//! These are part of the **language**, not of this library: `digit`, `letter`,
//! `or` and `except` are built into `safex-lang`, and a module cannot export a
//! set. So this crate adds no SafeX for Tier 1. It adds the evidence: each set
//! is compiled and asked about **every Unicode scalar value**, and compared
//! with a definition written here from the table in the specification
//! (<https://www.unicode.org/reports/tr44/> for White_Space).
//!
//! The general categories (`letter`, `uppercase letter`, `lowercase letter`)
//! have no oracle in Rust's standard library, so they are not repeated here:
//! `safex-lang/tests/unicode.rs` checks them.

use safex_lang::{compile, Options, Parameters};

/// How many scalar values are in the set, having checked every one.
fn check(set: &str, expected: impl Fn(char) -> bool) -> u32 {
    let source = format!("pattern p:\n    whole text\n    {set}\n");
    let options = Options::default();
    let pattern = compile(&source, None, &Parameters::new(), &options)
        .unwrap_or_else(|e| panic!("{set}: {e}"));
    let mut members = 0;
    let mut buffer = [0; 4];
    for c in (0..=0x10_FFFF).filter_map(char::from_u32) {
        let found = pattern.is_match(c.encode_utf8(&mut buffer)).unwrap();
        assert_eq!(found, expected(c), "{set}: U+{:04X}", u32::from(c));
        members += u32::from(found);
    }
    members
}

const SCALARS: u32 = 0x11_0000 - 0x800;

#[test]
fn ascii_sets() {
    assert_eq!(check("digit", |c| c.is_ascii_digit()), 10);
    assert_eq!(check("ascii letter", |c| c.is_ascii_alphabetic()), 52);
    assert_eq!(
        check("uppercase ascii letter", |c| c.is_ascii_uppercase()),
        26
    );
    assert_eq!(
        check("lowercase ascii letter", |c| c.is_ascii_lowercase()),
        26
    );
    assert_eq!(check("hex digit", |c| c.is_ascii_hexdigit()), 22);
}

#[test]
fn blank_sets() {
    assert_eq!(check("space", |c| c == ' '), 1);
    assert_eq!(check("tab", |c| c == '\t'), 1);
    // SAFEX20 lists U+000B; `is_ascii_whitespace` leaves it out.
    assert_eq!(check("whitespace", |c| matches!(c, '\t'..='\r' | ' ')), 6);
    // Rust's `is_whitespace` is the Unicode White_Space property.
    assert_eq!(check("unicode whitespace", char::is_whitespace), 25);
}

#[test]
fn any_and_the_operators() {
    assert_eq!(check("any character", |_| true), SCALARS);
    assert_eq!(
        check("any character except a line break", |c| c != '\n'
            && c != '\r'),
        SCALARS - 2
    );
    // Union, difference and left-to-right reading.
    assert_eq!(
        check("digit or ascii letter or \"_\"", |c| c
            .is_ascii_alphanumeric()
            || c == '_'),
        63
    );
    assert_eq!(
        check("hex digit except digit", |c| c.is_ascii_hexdigit()
            && !c.is_ascii_digit()),
        12
    );
    assert_eq!(
        check(
            "from \"a\" to \"f\" except one of \"b\", \"d\" or \"z\"",
            |c| { matches!(c, 'a' | 'c' | 'e' | 'f' | 'z') }
        ),
        5
    );
    assert_eq!(
        check("any character except from \"\\u{0}\" to \"\\u{9F}\"", |c| c
            > '\u{9F}'),
        SCALARS - 0xA0
    );
}
