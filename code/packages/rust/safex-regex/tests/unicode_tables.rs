//! # The built-in tables against the `regex` crate, scalar by scalar
//!
//! A class table that is off by one character changes what a pattern accepts
//! without any sign, so every one of the 1,112,064 scalars is checked for
//! every class spelled with a table, with and without case folding.

use safex_regex::{compile, CaptureMode, Options};

fn every_scalar() -> impl Iterator<Item = char> {
    (0..=0x10_FFFF_u32).filter_map(char::from_u32)
}

/// Both engines' sets for a one-character pattern.
fn agree(pattern: &str, options: &Options<'_>, theirs: &str) {
    let ours = compile(pattern, &options.captures(CaptureMode::Discard)).unwrap();
    let theirs = regex::Regex::new(theirs).unwrap();
    let set = ours
        .translation()
        .pattern
        .nodes
        .iter()
        .find_map(|n| match &n.kind {
            safex_vm::NodeKind::Set { ranges } => Some(ranges.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{pattern} is not one set"));
    let mut buffer = [0; 4];
    let mut members = 0;
    for c in every_scalar() {
        let v = u32::from(c);
        let at = set.partition_point(|&(_, high)| high < v);
        let mine = set.get(at).is_some_and(|&(low, _)| low <= v);
        members += u32::from(mine);
        assert_eq!(
            mine,
            theirs.is_match(c.encode_utf8(&mut buffer)),
            "{pattern} and U+{v:04X}"
        );
    }
    assert!(members > 0);
}

#[test]
fn shorthands_and_properties_are_exact() {
    let rust = Options::rust();
    for pattern in [
        r"\d",
        r"\D",
        r"\w",
        r"\W",
        r"\s",
        r"\S",
        r"\p{L}",
        r"\P{L}",
        r"\p{Lu}",
        r"\p{Ll}",
        r"\p{Nd}",
        r"\p{White_Space}",
        ".",
        "(?s).",
        "[^a-z]",
        r"(?-u:\d)",
        r"(?-u:\w)",
        r"(?-u:\s)",
    ] {
        agree(pattern, &rust, pattern);
    }
}

#[test]
fn case_folding_is_exact_where_it_is_offered() {
    let rust = Options::rust();
    for pattern in [
        "(?i)k",
        "(?i)s",
        "(?i)a",
        "(?i)[a-z]",
        "(?i)[^a-z]",
        r"(?i)\w",
        r"(?i)\W",
        r"(?i)\d",
        r"(?i)\s",
        "(?i)[j-t0-9_]",
        "(?i-u)k",
        "(?i-u)[a-z]",
    ] {
        agree(pattern, &rust, pattern);
    }
}

/// A non-ASCII character is accepted under `i` exactly when nothing else
/// folds to it.
#[test]
fn caseless_characters_are_the_ones_that_fold_to_themselves() {
    let mut options = Options::rust();
    options.flags = "i";
    let folding = regex::Regex::new(r"(?i)\A.\z").unwrap();
    assert!(folding.is_match("x"));
    let all: String = every_scalar().filter(|c| !c.is_ascii()).collect();
    let mut refused = 0_u32;
    // Sampled: one `regex` compile per character is the cost.
    for c in all.chars().step_by(97).chain("é中Σσςß😀①Ⓐ".chars()) {
        let re = regex::RegexBuilder::new(&regex::escape(&c.to_string()))
            .case_insensitive(true)
            .build()
            .unwrap();
        let cased = c
            .to_lowercase()
            .chain(c.to_uppercase())
            .any(|other| other != c && re.is_match(&other.to_string()));
        let ours = compile(&c.to_string(), &options);
        if cased {
            assert!(ours.is_err(), "U+{:04X} has another case", u32::from(c));
        }
        refused += u32::from(ours.is_err());
    }
    assert!(refused > 20);
}
