//! Multi-line `^`/`$` (`(?m)`), and inline and scoped flag groups (#22595).
//!
//! Every expected answer is written out by hand and is what the `regex` crate
//! answers for the same pattern, unless a comment says otherwise. None of it is
//! computed by running `regex`.

use regex_engine::checked::{CheckedPattern, CompileError, CompileLimits, MatchLimits, MatchMode};
use regex_engine::{Captures, Regex, RegexBuilder};

/// The `(start, end)` byte spans `find_iter` reports.
fn spans(pattern: &str, text: &str) -> Vec<(usize, usize)> {
    let re = Regex::new(pattern).unwrap_or_else(|e| panic!("{pattern:?}: {e}"));
    re.find_iter(text).map(|m| (m.start(), m.end())).collect()
}

/// Assert, for each `(pattern, input, expected)` row, whether `pattern` matches.
/// `is_match`, `find` and `captures` run separate VM loops, so ask all three.
fn check(rows: &[(&str, &str, bool)]) {
    for &(pattern, input, expected) in rows {
        let re = Regex::new(pattern).unwrap_or_else(|e| panic!("{pattern:?}: {e}"));
        assert_eq!(re.is_match(input), expected, "{pattern:?} on {input:?}");
        assert_eq!(re.find(input).is_some(), expected, "{pattern:?} {input:?}");
        assert_eq!(
            re.captures(input).is_some(),
            expected,
            "{pattern:?} {input:?}"
        );
    }
}

/// An anchor alone matches the empty string wherever it holds, so `find_iter`
/// lists exactly those positions. This is the table on `Assertion` in `ast.rs`.
#[test]
fn anchor_positions() {
    //  a b \n c d \n
    // 0 1 2  3 4 5  6
    let text = "ab\ncd\n";
    for (pattern, expected) in [
        ("^", &[0][..]),
        ("$", &[6]),
        (r"\A", &[0]),
        (r"\z", &[6]),
        ("(?m)^", &[0, 3, 6]),
        ("(?m)$", &[2, 5, 6]),
        (r"(?m)\A", &[0]),
        (r"(?m)\z", &[6]),
    ] {
        let expected: Vec<_> = expected.iter().map(|&p| (p, p)).collect();
        assert_eq!(spans(pattern, text), expected, "{pattern:?}");
    }
}

#[test]
fn empty_lines_and_empty_text() {
    for (pattern, text, expected) in [
        ("(?m)^", "a\n\nb", &[(0, 0), (2, 2), (3, 3)][..]),
        ("(?m)$", "a\n\nb", &[(1, 1), (2, 2), (4, 4)]),
        ("(?m)^$", "a\n\nb", &[(2, 2)]),
        ("(?m)^$", "a\n\nb\n", &[(2, 2), (5, 5)]),
        ("(?m)^$", "\n\n", &[(0, 0), (1, 1), (2, 2)]),
        ("(?m)^$", "", &[(0, 0)]),
        ("^$", "", &[(0, 0)]),
        ("^$", "\n", &[]),
        (
            "(?m)^.*$",
            "one\n\ntwo\n",
            &[(0, 3), (4, 4), (5, 8), (9, 9)],
        ),
        ("(?m)^.+$", "one\n\ntwo\n", &[(0, 3), (5, 8)]),
    ] {
        assert_eq!(spans(pattern, text), expected, "{pattern:?} on {text:?}");
    }
}

#[test]
fn dollar_before_a_final_newline() {
    check(&[
        // Unlike Perl, plain `$` means the very end.
        ("a$", "a\n", false),
        (r"a\n$", "a\n", true),
        ("(?m)a$", "a\n", true),
        ("a$", "a\nb", false),
        ("(?m)a$", "a\nb", true),
        ("(?m)^b", "a\nb", true),
        ("^b", "a\nb", false),
    ]);
}

#[test]
fn only_line_feed_ends_a_line() {
    check(&[
        ("(?m)a$", "a\r\n", false),
        (r"(?m)a\r$", "a\r\n", true),
        ("(?m)^b", "a\rb", false),
        ("(?m)^b", "a\u{2028}b", false),
        ("(?m)^b", "a\u{0B}b", false),
    ]);
}

/// The unanchored scan must keep seeding after position 0, both on the first
/// search and when `find_iter` resumes from a later offset.
#[test]
fn leading_multi_line_caret_searches_every_line() {
    assert_eq!(spans("(?m)^b", "a\nb\nab\nb"), [(2, 3), (7, 8)]);
    assert_eq!(spans("(?m)(^b)", "a\nb"), [(2, 3)]);
    assert_eq!(spans("(?m)(?:^b|^c)", "a\nb\nc"), [(2, 3), (4, 5)]);
    assert_eq!(spans("(?m)^a", "aa\naa"), [(0, 1), (3, 4)]);
    // Without `(?m)`, or with `\A`, only position 0 can match.
    assert_eq!(spans("^a", "a\na"), [(0, 1)]);
    assert_eq!(spans(r"(?m)\Aa", "a\na"), [(0, 1)]);
    // One anchored branch and one line branch.
    assert_eq!(spans(r"(?m)\Aa|^b", "a\na\nb"), [(0, 1), (4, 5)]);
    // Byte offsets after multi-byte characters.
    assert_eq!(spans("(?m)^é$", "é\né"), [(0, 2), (3, 5)]);
}

#[test]
fn replace_all_and_captures_on_lines() {
    let re = Regex::new("(?m)^").unwrap();
    assert_eq!(re.replace_all("a\n\nb\n", "> "), "> a\n> \n> b\n> ");
    let re = Regex::new("(?m)$").unwrap();
    assert_eq!(re.replace_all("a\n\nb\n", ";"), "a;\n;\nb;\n;");
    let re = Regex::new(r"(?m)^(\w+)=(\w*)$").unwrap();
    assert_eq!(re.replace_all("a=1\nb=\nno\n", "$2:$1"), "1:a\n:b\nno\n");
    let keys: Vec<_> = re
        .captures_iter("a=1\nb=\nno\n")
        .map(|c: Captures| c.get(1).unwrap().as_str().to_string())
        .collect();
    assert_eq!(keys, ["a", "b"]);
    // The shape a token grammar uses: a lazy body up to the end of the line.
    assert_eq!(spans(r"--.*?(?m:$)", "x --y\n--z"), [(2, 5), (6, 9)]);
}

#[test]
fn inline_flags_apply_from_where_they_appear() {
    check(&[
        ("^a(?m)$", "a\nb", true),
        // The `^` comes before the directive, so it is still a text anchor.
        ("^b(?m)$", "a\nb", false),
        ("(?m)^a(?-m)$", "x\na", true),
        ("(?m)^a(?-m)$", "a\nx", false),
        ("a(?i)b", "aB", true),
        ("a(?i)b", "Ab", false),
        ("a(?i)b(?-i)c", "aBc", true),
        ("a(?i)b(?-i)c", "aBC", false),
        ("a(?s).b", "a\nb", true),
        (".(?s)a", "\na", false),
        ("(?s).(?-s).", "\na", true),
        ("(?s).(?-s).", "a\n", false),
        // Two directives in a row, and one after the leading group.
        ("(?i)(?m)^b$", "a\nB", true),
        // To the end of the enclosing group, across `|`.
        ("(?:x(?i)y|z)w", "Zw", true),
        ("(?:x(?i)y|z)w", "xYw", true),
        ("(?:x(?i)y|z)w", "zW", false),
        ("x(?i)y|z", "Z", true),
        // A capturing group ends the scope too.
        ("((?i)a)b", "Ab", true),
        ("((?i)a)b", "aB", false),
        ("(?m)(?:(?-m)^a)$", "x\na", false),
        ("(?m)(?:(?-m)x)^a", "x\na", false),
    ]);
}

#[test]
fn scoped_flag_groups() {
    check(&[
        ("(?m:^)b", "a\nb", true),
        ("(?m:^)a$", "x\na\ny", false),
        ("a(?m:$)", "a\nb", true),
        ("(?m:^a$)", "x\na\ny", true),
        ("(?m:^a)$", "x\na\ny", false),
        ("(?i:ab)c", "ABc", true),
        ("(?i:ab)c", "ABC", false),
        ("(?s:a.)b.", "a\nbc", true),
        ("(?s:a.)b.", "abb\n", false),
        ("(?i)a(?-i:b)c", "AbC", true),
        ("(?i)a(?-i:b)c", "ABC", false),
        ("(?m)(?-m:^)b", "a\nb", false),
        // Combined forms.
        ("(?im)^b$", "a\nB\nc", true),
        ("(?m)x(?i-m:a$)", "xA", true),
        ("(?m)x(?i-m:a$)", "xa\n", false),
        ("(?m)x(?i-m:a)$", "xA\n", true),
        ("(?ms-i:a.^b)", "a\nb", true),
        // `i` reaches every kind of character atom.
        (r"(?i:[a-c]\x64é)", "BDÉ", true),
        (r"(?i:k)", "\u{212A}", true),
        (r"(?i:[^a])", "A", false),
        (r"(?i)(?-i:[^a])", "A", true),
        (r"(?i:[\P{Alphabetic}])", "a", false),
        (r"(?i:\w)+(?i:a){2}", "xAa", true),
        ("(?i:(a))(?:b)", "Ab", true),
    ]);
    // A scoped group captures nothing and takes a quantifier.
    let re = Regex::new("(?i:a(b))+").unwrap();
    let caps = re.captures("ABab").unwrap();
    assert_eq!(caps.len(), 2);
    assert_eq!(caps.get(0).unwrap().as_str(), "ABab");
    assert_eq!(caps.get(1).unwrap().as_str(), "b");
}

#[test]
fn inline_flags_override_the_builder() {
    let ci = |p: &str| RegexBuilder::new(p).case_insensitive(true).build().unwrap();
    assert!(ci("ab").is_match("AB"));
    assert!(!ci("(?-i)ab").is_match("AB"));
    assert!(ci("a(?-i:b)").is_match("Ab"));
    assert!(!ci("a(?-i:b)").is_match("AB"));
    assert!(!ci(r"(?-i:[\P{Alphabetic}a])").is_match("A"));
    let dot = |p: &str| {
        RegexBuilder::new(p)
            .dot_matches_new_line(true)
            .build()
            .unwrap()
    };
    assert!(dot("a.b").is_match("a\nb"));
    assert!(!dot("(?-s)a.b").is_match("a\nb"));
    assert!(!dot("a(?-s:.)b").is_match("a\nb"));
}

#[test]
fn malformed_or_unsupported_flag_groups_are_refused() {
    let only_leading =
        |c: char| format!("flag `{c}` is only supported in a `(?…)` at the start of the pattern");
    for (pattern, message) in [
        ("a(?)", "empty flag group `(?)`".to_string()),
        ("a(?-)", "flag negation `-` with no flag after it".into()),
        ("(?i-:a)", "flag negation `-` with no flag after it".into()),
        ("a(?--i)", "repeated `-` in a flag group".into()),
        ("a(?mm)", "flag `m` given twice".into()),
        ("a(?i-i)", "flag `i` given twice".into()),
        ("a(?m", "unclosed flag group `(?`".into()),
        ("(?m:a", "unclosed group `(`".into()),
        ("a(?mq)", "unsupported group flag `(?q`".into()),
        ("a(?u)", only_leading('u')),
        ("(?-u:a)", only_leading('u')),
        ("a(?U)", only_leading('U')),
        ("(?x:a)", only_leading('x')),
        // A directive is not something that can be repeated.
        ("a(?m)*", "quantifier with nothing to repeat".into()),
        // `regex` accepts CRLF mode; this engine has none.
        ("a(?R)", "unsupported group flag `(?R`".into()),
    ] {
        let error = Regex::new(pattern)
            .err()
            .unwrap_or_else(|| panic!("{pattern:?} should be refused"));
        assert_eq!(
            error.to_string(),
            format!("regex parse error: {message}"),
            "{pattern:?}"
        );
    }
    // The leading group still takes `u`, `U` and `x`, as before.
    check(&[
        (r"(?-u)\w", "é", false),
        (r"(?-u)(?i:a)", "A", true),
        ("(?Ux)a", "a", true),
    ]);
}

#[test]
fn checked_profile_still_refuses_flags_and_has_no_lines() {
    for pattern in ["(?m)^a", "(?m:^a)", "a(?i)b", "(?i:a)", "(?-m)$", "(?s:.)"] {
        let result = CheckedPattern::compile(pattern, CompileLimits::default());
        assert!(
            matches!(result, Err(CompileError::Unsupported { .. })),
            "{pattern:?}: {result:?}"
        );
    }
    for (pattern, text) in [("^b", "a\nb"), ("a$", "a\nb"), ("a$", "a\n")] {
        let compiled = CheckedPattern::compile(pattern, CompileLimits::default()).unwrap();
        let found = compiled.is_match(text, MatchMode::Search, MatchLimits::default());
        assert_eq!(found, Ok(false), "{pattern:?} on {text:?}");
    }
}

/// `*`, `+` and `?` after a flag directive are errors, but a `{` there has
/// nothing to repeat and is read as text, as this profile reads any such `{`.
#[test]
fn brace_after_a_flag_directive_is_literal_text() {
    for pattern in ["a(?m)*", "a(?m)+", "a(?m)?"] {
        assert!(Regex::new(pattern).is_err(), "{pattern}");
    }
    let regex = Regex::new("a(?m){2}").unwrap();
    assert_eq!(regex.find("xa{2}").map(|m| m.as_str()), Some("a{2}"));
    assert!(!regex.is_match("aa"));
}
