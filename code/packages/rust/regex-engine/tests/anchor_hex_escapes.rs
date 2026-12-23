//! The anchors `\A` `\z` and the code-point escapes `\x` `\u` `\U`.
//!
//! Every expected answer is written out by hand and is what the `regex` crate
//! answers for the same pattern, unless a comment says otherwise. None of it is
//! computed by running `regex`.

use regex_engine::{Regex, RegexBuilder};

/// Assert, for each `(pattern, input, expected)` row, whether `pattern` matches.
fn check(rows: &[(&str, &str, bool)]) {
    for &(pattern, input, expected) in rows {
        let re = Regex::new(pattern).unwrap_or_else(|e| panic!("{pattern:?}: {e}"));
        assert_eq!(re.is_match(input), expected, "{pattern:?} on {input:?}");
    }
}

/// Assert that each pattern is refused with exactly this message.
fn refused(rows: &[(&str, &str)]) {
    for &(pattern, message) in rows {
        let error = Regex::new(pattern)
            .err()
            .unwrap_or_else(|| panic!("{pattern:?} should be refused"));
        assert_eq!(
            error.to_string(),
            format!("regex parse error: {message}"),
            "{pattern:?}"
        );
    }
}

#[test]
fn text_anchors_ignore_line_boundaries() {
    let text = "one\ntwo";
    for flags in ["", "(?m)", "(?-m)", "(?ms)"] {
        for (body, expected) in [
            (r"\Aone", true),
            (r"\Atwo", false),
            (r"two\z", true),
            (r"one\z", false),
            (r"\Aone\ntwo\z", true),
        ] {
            let pattern = format!("{flags}{body}");
            check(&[(&pattern, text, expected)]);
        }
    }
    check(&[
        (r"\A\z", "", true),
        (r"\A\z", "a", false),
        (r"\A\z", "\n", false),
        // `\z` is after a final newline, not before it.
        (r"a\z", "a\n", false),
        (r"a\n\z", "a\n", true),
        (r"\Ab", "ab", false),
        (r"a\Ab", "ab", false),
        (r"a\zb", "ab", false),
        (r"(?:\Aa|c\z)", "xxc", true),
        (r"(?:\Aa|c\z)", "xax", false),
    ]);
}

#[test]
fn text_anchors_report_extents() {
    let re = Regex::new(r"\A\x61+").unwrap();
    assert_eq!(
        re.find("aab aa").map(|m| (m.start(), m.end())),
        Some((0, 2))
    );
    assert_eq!(re.replace_all("aab aa", "x"), "xb aa");
    let re = Regex::new(r"a\z").unwrap();
    assert_eq!(re.find("aaa").map(|m| (m.start(), m.end())), Some((2, 3)));
}

#[test]
fn every_form_names_the_character() {
    for pattern in [
        r"\x41",
        r"\x{41}",
        r"\x{00000041}",
        r"\u0041",
        r"\u{41}",
        r"\U00000041",
        r"\U{41}",
    ] {
        check(&[
            (&format!("^{pattern}$"), "A", true),
            (&format!("^{pattern}$"), "a", false),
            (&format!("^[{pattern}]$"), "A", true),
            (&format!("^[{pattern}]$"), "4", false),
            (&format!("^[^{pattern}]$"), "A", false),
            (&format!("^[^{pattern}]$"), "B", true),
        ]);
    }
    // Hex digits are case-insensitive.
    check(&[
        (r"\x4A\x4a", "JJ", true),
        (r"\u00E9\u00e9", "éé", true),
        (r"\x{1F600}", "😀", true),
        (r"\U0001f600", "😀", true),
        (r"\xE9", "é", true), // a code point, not a byte, in Unicode mode
    ]);
}

#[test]
fn fixed_width_forms_stop_at_their_width() {
    check(&[
        (r"^\x414$", "A4", true),
        (r"^\u00414$", "A4", true),
        (r"^\U000000414$", "A4", true),
        (r"^\x41{3}$", "AAA", true),
        (r"^\x{41}{3}$", "AAA", true),
        (r"^\x41+$", "AA", true),
    ]);
}

/// An escaped metacharacter written as a code point is only a literal.
#[test]
fn code_points_are_never_syntax() {
    check(&[
        (r"^a\x2Eb$", "a.b", true),
        (r"^a\x2Eb$", "axb", false),
        (r"^\x28\x29\x2A\x7C\x5C$", "()*|\\", true),
        (r"^[\x5Ea]$", "^", true),
        (r"^[\x5Ea]$", "b", false),
        (r"^[a\x2Dc]$", "-", true),
        (r"^[a\x2Dc]$", "b", false),
        (r"^[\x5D]$", "]", true),
        (r"^[\x5C]$", "\\", true),
    ]);
}

#[test]
fn boundaries_of_the_scalar_range() {
    check(&[
        (r"^\x00$", "\0", true),
        (r"^\x{0}$", "\0", true),
        (r"^\x{D7FF}$", "\u{D7FF}", true),
        (r"^\x{E000}$", "\u{E000}", true),
        (r"^\x{10FFFF}$", "\u{10FFFF}", true),
        (r"^\u{10ffff}$", "\u{10FFFF}", true),
        (r"^\U0010FFFF$", "\u{10FFFF}", true),
        (r"^\uFFFF$", "\u{FFFF}", true),
    ]);
}

#[test]
fn code_points_are_range_endpoints() {
    check(&[
        (r"^[\x00-\x1F]+$", "\0\t\n\u{1F}", true),
        (r"^[\x00-\x1F]+$", " ", false),
        (r"^[^\x00-\x1F]+$", "a b", true),
        (r"^[\x41-C]$", "B", true),
        (r"^[A-\u0043]$", "C", true),
        (r"^[A-\U{43}]$", "D", false),
        (r"^[\x{41}-\x{41}]$", "A", true),
        (r"^[\x{D7FF}-\x{E000}]$", "\u{E000}", true),
        (r"^[^\x00-\x{10FFFF}]$", "a", false),
        (r"^[\x00-\x{10FFFF}]$", "\u{10FFFF}", true),
        (r"^[\x30-\x39\s]+$", "1 2", true),
    ]);
    refused(&[
        (r"[\x42-\x41]", "invalid class range B-A"),
        (r"[b-\u0061]", "invalid class range b-a"),
        (r"[\x41-\d]", "class escape cannot be a range endpoint"),
    ]);
}

#[test]
fn code_points_fold_under_case_insensitivity() {
    check(&[
        (r"(?i)\x41", "a", true),
        (r"(?i)\u{3C3}", "Σ", true),
        (r"(?i)\u{3C3}", "ς", true),
        (r"(?i)\x6B", "\u{212A}", true), // k and the Kelvin sign
        (r"(?i)^[\x61-\x7A]+$", "ABC", true),
        (r"(?i)[^\x41]", "a", false),
        (r"(?i-u)\x41", "a", true),
        (r"(?i-u)\x6B", "\u{212A}", false),
    ]);
    for pattern in [r"\x41", r"^[\x41]$"] {
        let re = RegexBuilder::new(pattern)
            .case_insensitive(true)
            .build()
            .unwrap();
        assert!(re.is_match("a"), "{pattern:?}");
    }
}

#[test]
fn ascii_mode() {
    check(&[
        (r"(?-u)^\x7F$", "\u{7F}", true),
        (r"(?-u)^[\x00-\x7F]+$", "ab", true),
        // Only the brace-less `\x` names a byte; the other forms stay
        // characters.
        (r"(?-u)^\x{E9}$", "é", true),
        (r"(?-u)^\u00E9$", "é", true),
    ]);
    let byte = |n| format!("`\\x{n}` is a raw byte under `(?-u)`, which cannot match text");
    refused(&[
        (r"(?-u)\x80", &byte("80")),
        (r"(?-u)\xff", &byte("FF")),
        (r"(?-u)[\xE9]", &byte("E9")),
        (r"(?-u)[\x00-\xFF]", &byte("FF")),
    ]);
}

#[test]
fn malformed_escapes_are_refused() {
    for letter in ['x', 'u', 'U'] {
        let width = match letter {
            'x' => 2,
            'u' => 4,
            _ => 8,
        };
        let few = format!("too few hex digits in `\\{letter}` escape: expected {width}");
        let bad = |c: char| format!("invalid hex digit `{c}` in `\\{letter}` escape");
        let unclosed = format!("unclosed `\\{letter}{{`");
        let empty = format!("empty braces in `\\{letter}{{}}`");
        let many = format!("too many hex digits in `\\{letter}{{…}}` (at most 8)");
        let short = "0".repeat(width - 1);
        refused(&[
            (&format!(r"\{letter}"), &few),
            (&format!(r"\{letter}{short}"), &few),
            (&format!(r"[\{letter}"), &few),
            (&format!(r"\{letter}{short}g"), &bad('g')),
            (&format!(r"[\{letter}{short}]"), &bad(']')),
            (&format!(r"\{letter}{{"), &unclosed),
            (&format!(r"\{letter}{{41"), &unclosed),
            (&format!(r"[\{letter}{{41"), &unclosed),
            (&format!(r"\{letter}{{}}"), &empty),
            (&format!(r"[\{letter}{{}}]"), &empty),
            (&format!(r"\{letter}{{4g}}"), &bad('g')),
            (&format!(r"\{letter}{{ 41}}"), &bad(' ')),
            (&format!(r"\{letter}{{-1}}"), &bad('-')),
            (&format!(r"\{letter}{{+1}}"), &bad('+')),
            // `regex` accepts this one: nine digits, but the value is `A`.
            (&format!(r"\{letter}{{000000041}}"), &many),
            (&format!(r"\{letter}{{FFFFFFFFFFFFFFFF}}"), &many),
        ]);
    }
    // `\x0` is one digit short.
    refused(&[(r"\x0", "too few hex digits in `\\x` escape: expected 2")]);
}

#[test]
fn surrogates_and_out_of_range_values_are_refused() {
    let surrogate = |l, v| format!("`\\{l}` escape U+{v} is a surrogate, not a character");
    let above = |l, v| format!("`\\{l}` escape U+{v} is above U+10FFFF");
    refused(&[
        (r"\x{D800}", &surrogate('x', "D800")),
        (r"\u{D800}", &surrogate('u', "D800")),
        (r"\uDFFF", &surrogate('u', "DFFF")),
        (r"\U0000DABC", &surrogate('U', "DABC")),
        (r"[\U{dfff}]", &surrogate('U', "DFFF")),
        // A UTF-16 pair is two surrogates, not one character.
        (r"\uD83D\uDE00", &surrogate('u', "D83D")),
        (r"[a-\uD800]", &surrogate('u', "D800")),
        (r"\x{110000}", &above('x', "110000")),
        (r"\U00110000", &above('U', "110000")),
        (r"\u{FFFFFFFF}", &above('u', "FFFFFFFF")),
        (r"\UFFFFFFFF", &above('U', "FFFFFFFF")),
        (r"[\x{110000}]", &above('x', "110000")),
    ]);
}

/// An anchor is a position, so a class cannot hold it.
#[test]
fn anchors_are_refused_in_a_class() {
    refused(&[
        (r"[\A]", r"unsupported escape `\A`"),
        (r"[^\z]", r"unsupported escape `\z`"),
        (r"[a-\z]", r"unsupported escape `\z`"),
        (r"\Z", r"unsupported escape `\Z`"),
    ]);
}

/// Truncating or splicing a valid pattern anywhere must give an answer, never a
/// panic.
#[test]
fn every_prefix_compiles_or_errors() {
    let full = r"\A[\x00-\x{10FFFF}\u{41}\U00000042é]\x41\z(?:\u00e9)";
    let chars: Vec<char> = full.chars().collect();
    for start in 0..chars.len() {
        for end in start..=chars.len() {
            let piece: String = chars[start..end].iter().collect();
            let _ = Regex::new(&piece);
            let _ = Regex::new(&format!("(?-u){piece}é"));
        }
    }
}

/// 0.8.0 extends the legacy profile only.
#[test]
fn checked_profile_still_refuses_all_of_these() {
    use regex_engine::checked::{CheckedPattern, CompileError, CompileLimits};
    for pattern in [
        r"\A",
        r"\z",
        r"\x41",
        r"\x{41}",
        r"\u0041",
        r"\U00000041",
        r"[\x41]",
        r"[a-\x41]",
    ] {
        assert!(
            matches!(
                CheckedPattern::compile(pattern, CompileLimits::default()),
                Err(CompileError::Unsupported { .. })
            ),
            "{pattern:?}"
        );
    }
}
