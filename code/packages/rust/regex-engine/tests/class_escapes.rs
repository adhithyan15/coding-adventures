//! Escapes inside bracket classes, and escapes the engine does not know.
//!
//! Every expected answer here is written out by hand and is what the `regex`
//! crate answers for the same pattern, unless a comment says otherwise. None of
//! it is computed by running `regex`, so these pin the behaviour on their own.

use regex_engine::{escape, Regex, RegexBuilder};

/// Assert, for each `(pattern, input, expected)` row, whether `pattern` matches.
fn check(rows: &[(&str, &str, bool)]) {
    for &(pattern, input, expected) in rows {
        let re = Regex::new(pattern).unwrap_or_else(|e| panic!("{pattern:?}: {e}"));
        assert_eq!(re.is_match(input), expected, "{pattern:?} on {input:?}");
    }
}

#[test]
fn negated_space_in_a_class() {
    check(&[
        (r"[\S]", "a", true),
        (r"[\S]", "S", true),
        (r"[\S]", " ", false),
        (r"[\S]", "\n", false),
        (r"[\S]", "\u{3000}", false), // ideographic space
        (r"[^\S]", "a", false),
        (r"[^\S]", "S", false),
        (r"[^\S]", " ", true),
        (r"[^\S]", "\u{3000}", true),
        (r"[\s\S]", "a", true),
        (r"[\s\S]", " ", true),
        (r"[\s\S]", "\n", true),
        (r"[^\s\S]", "a", false),
        (r"[^\s\S]", " ", false),
        (r"[^\s\S]", "", false),
    ]);
}

#[test]
fn negated_digit_in_a_class() {
    check(&[
        (r"[\D]", "a", true),
        (r"[\D]", "D", true),
        (r"[\D]", "7", false),
        (r"[\D]", "\u{0663}", false), // Arabic-Indic three is a digit
        (r"[^\D]", "a", false),
        (r"[^\D]", "D", false),
        (r"[^\D]", "7", true),
        (r"[^\D]", "\u{0663}", true),
        (r"[^\d\D]", "7", false),
        (r"[^\d\D]", "a", false),
    ]);
}

#[test]
fn negated_word_in_a_class() {
    check(&[
        (r"[\W]", "-", true),
        (r"[\W]", "W", false),
        (r"[\W]", "a", false),
        (r"[\W]", "é", false),
        (r"[^\W]", "-", false),
        (r"[^\W]", "W", true),
        (r"[^\W]", "é", true),
        (r"[^\w\W]", "a", false),
        (r"[^\w\W]", "-", false),
    ]);
}

#[test]
fn negated_property_in_a_class() {
    check(&[
        (r"[\P{Nd}]", "a", true),
        (r"[\P{Nd}]", "7", false),
        (r"[\P{Nd}]", "}", true),
        (r"[^\P{Alphabetic}]", "a", true),
        (r"[^\P{Alphabetic}]", "7", false),
    ]);
}

/// The complement is *added* to the union; it does not invert its neighbours.
#[test]
fn negated_items_union_with_their_neighbours() {
    check(&[
        (r"[\S ]", " ", true),
        (r"[\S ]", "\t", false),
        (r"[\S ]", "a", true),
        (r"[^\S\n]", " ", true), // "whitespace other than newline"
        (r"[^\S\n]", "\n", false),
        (r"[^\S\n]", "a", false),
        (r"[\D5]", "5", true),
        (r"[\D5]", "6", false),
        (r"[^\Wa-c]", "b", false),
        (r"[^\Wa-c]", "d", true),
        (r"[^\Wa-c]", "-", false),
        // Two complements: only a scalar that is both a digit and a space could
        // be excluded, and there is none.
        (r"[\D\S]", "7", true),
        (r"[\D\S]", " ", true),
    ]);
}

/// Complements must cover the whole scalar range, on both sides of the
/// surrogate hole.
#[test]
fn complements_reach_the_ends_of_unicode() {
    check(&[
        (r"[\S]", "\0", true),
        (r"[\S]", "\u{D7FF}", true),
        (r"[\S]", "\u{E000}", true),
        (r"[\S]", "\u{10FFFF}", true),
        (r"[^\s\S]", "\0", false),
        (r"[^\s\S]", "\u{D7FF}", false),
        (r"[^\s\S]", "\u{E000}", false),
        (r"[^\s\S]", "\u{10FFFF}", false),
    ]);
}

/// `(?-u)` uses the ASCII sets, so their complements include all non-ASCII.
/// (`regex`'s `&str` API rejects these patterns, since its complement is over
/// bytes; here the complement is over scalar values, as for a bare `\W`.)
#[test]
fn ascii_mode_complements() {
    check(&[
        (r"(?-u)[\W]", "é", true),
        (r"(?-u)[^\W]", "é", false),
        (r"(?-u)[\D]", "\u{0663}", true),
        (r"(?-u)[\S]", "\u{3000}", true),
    ]);
}

/// `\p{M}` is not closed under case folding: U+0345 is a mark that folds with
/// the letters `ι`/`Ι`. `regex` folds the property, then complements it.
#[test]
fn case_insensitive_negated_property_folds_before_complementing() {
    check(&[
        (r"[\P{M}]", "ι", true),
        (r"(?i)[\P{M}]", "ι", false),
        (r"(?i)[\P{M}]", "Ι", false),
        (r"(?i)[\P{M}]", "\u{0345}", false),
        (r"(?i)[\P{M}]", "a", true),
        (r"(?i)[^\P{M}]", "ι", true),
        (r"(?i)[^\P{M}]", "a", false),
        // The bare escape already behaved this way; the class must agree.
        (r"(?i)\P{M}", "ι", false),
        // A positive item beside it can still admit the letter.
        (r"(?i)[\P{M}ι]", "Ι", true),
        // Shorthand sets are closed under folding.
        (r"(?i)[\S]", "A", true),
        (r"(?i)[^\W]", "\u{212A}", true), // Kelvin sign
        (r"(?i)[\W]", "\u{212A}", false),
    ]);
    // The builder flag must count the same as the inline one.
    let re = RegexBuilder::new(r"[\P{M}]")
        .case_insensitive(true)
        .build()
        .unwrap();
    assert!(!re.is_match("ι"));
    assert!(re.is_match("a"));
}

#[test]
fn negated_classes_work_with_extents_and_replacement() {
    let re = Regex::new(r"[\S]+").unwrap();
    assert_eq!(re.find("  ab cd").unwrap().as_str(), "ab");
    assert_eq!(re.replace_all("ab cd", "x"), "x x");
}

#[test]
fn unknown_escapes_are_refused() {
    let refused = [
        r"\q",
        r"\e",
        r"\y",
        r"\Z",
        r"\1",
        r"\9",
        r"\<",
        r"\>",
        r"\é",
        // `regex` gives these (and `\<` `\>` above) a meaning that this engine
        // does not implement. Refusing is better than matching the letter.
        r"\a",
        r"\A",
        r"\z",
        r"\x41",
        r"\u0041",
        r"\U00000041",
        // The same inside a class.
        r"[\q]",
        r"[^\q]",
        r"[a\q]",
        r"[\1]",
        r"[\é]",
        r"[\<]",
        r"[\x41]",
        // Assertions and the NUL escape are not characters a class can hold.
        r"[\b]",
        r"[\B]",
        r"[\A]",
        r"[\z]",
        r"[\0]",
        // Nor can an escape end a range.
        r"[a-\q]",
        r"[a-\b]",
        r"[a-\S]",
        r"[\S-\q]",
    ];
    for pattern in refused {
        assert!(
            Regex::new(pattern).is_err(),
            "{pattern:?} should be refused"
        );
    }
    assert_eq!(
        Regex::new(r"a\qb").unwrap_err().to_string(),
        r"regex parse error: unsupported escape `\q`"
    );
}

/// Every ASCII punctuation character (and space) may be escaped, in or out of a
/// class, and stands for itself. `<` and `>` are not punctuation escapes: in
/// `regex` they are word-boundary assertions, which this engine lacks.
#[test]
fn escaped_punctuation_stays_literal() {
    for c in (' '..='~').filter(|c| !c.is_ascii_alphanumeric() && !matches!(c, '<' | '>')) {
        for pattern in [format!(r"^\{c}$"), format!(r"^[\{c}]$")] {
            let re = Regex::new(&pattern).unwrap_or_else(|e| panic!("{pattern:?}: {e}"));
            assert!(re.is_match(&c.to_string()), "{pattern:?}");
            assert!(!re.is_match("q"), "{pattern:?}");
        }
    }
    // So `escape`'s output is always accepted.
    let all: String = (' '..='~').collect();
    assert!(Regex::new(&escape(&all)).unwrap().is_match(&all));
}

#[test]
fn supported_letter_escapes_are_unchanged() {
    check(&[
        (r"^\n\r\t\f\v\0$", "\n\r\t\u{0C}\u{0B}\0", true),
        (r"^[\n][\r][\t][\f][\v]$", "\n\r\t\u{0C}\u{0B}", true),
        (r"\bab\B", "abc", true),
    ]);
}
