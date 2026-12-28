//! # Every construct, and every refusal at its exact span

use safex_regex::{
    compile, compile_bytes, translate, ApiMode, CaptureMode, Code, Options, RegexError,
};
use safex_vm::{DiagnosticId, Limits, MatchError, MatchResource};
use std::collections::BTreeSet;

fn rust() -> Options<'static> {
    Options::rust()
}

fn es() -> Options<'static> {
    Options::ecmascript("u")
}

/// The first match of each text, as the matched substring.
fn check(pattern: &str, options: &Options<'_>, cases: &[(&str, Option<&str>)]) {
    let re = compile(pattern, options).unwrap_or_else(|e| panic!("{pattern}: {e}"));
    for &(text, want) in cases {
        let got = re.find(text).unwrap().map(|m| &text[m.span]);
        assert_eq!(got, want, "{pattern} {:?} on {text:?}", options.flags);
        assert_eq!(re.is_match(text).unwrap(), want.is_some());
    }
}

fn flagged(mut options: Options<'static>, flags: &'static str) -> Options<'static> {
    options.flags = flags;
    options
}

#[test]
fn literals_and_escapes() {
    for options in [rust(), es()] {
        check("abc", &options, &[("xabcx", Some("abc")), ("ab", None)]);
        check(r"a\.b", &options, &[("a.b", Some("a.b")), ("axb", None)]);
        check(
            r"\n\r\t\f\v",
            &options,
            &[("\n\r\t\x0C\x0B", Some("\n\r\t\x0C\x0B"))],
        );
        check(r"\x41B\u{43}", &options, &[("ABC", Some("ABC"))]);
        check("é中😀", &options, &[("é中😀", Some("é中😀"))]);
        check("a\0b", &options, &[("a\0b", Some("a\0b")), ("ab", None)]);
        check(
            r"\^\$\\\.\*\+\?\(\)\[\]\{\}\|\/",
            &options,
            &[(r"^$\.*+?()[]{}|/", Some(r"^$\.*+?()[]{}|/"))],
        );
    }
    check(
        r"\a\-\#\ \~\x{1F600}\U0001F600\U{41}\u0041",
        &rust(),
        &[("\x07-# ~😀😀AA", Some("\x07-# ~😀😀AA"))],
    );
    check("a}]", &rust(), &[("a}]", Some("a}]"))]);
    check(r"\cJ\cj\0", &es(), &[("\n\n\0", Some("\n\n\0"))]);
    check(r"😀", &es(), &[("😀", Some("😀"))]);
    check(r"\u{1F600}+", &es(), &[("😀😀", Some("😀😀"))]);
}

#[test]
fn classes() {
    for options in [rust(), es()] {
        check("[a-cx]+", &options, &[("zabcxz", Some("abcx"))]);
        check(
            "[^a-c]",
            &options,
            &[("abcd", Some("d")), ("abc", None), ("\n", Some("\n"))],
        );
        check(r"[\d_-]+", &options, &[("a1_-2b", Some("1_-2"))]);
        check(r"[^\W\d]+", &options, &[("12ab34", Some("ab"))]);
        check("[-a]+[b-]+", &options, &[("-a-b", Some("-a-b"))]);
    }
    check("[[:alpha:]]+[[:^alpha:]]", &rust(), &[("ab1", Some("ab1"))]);
    for (name, inside, outside) in [
        ("alnum", "9", "_"),
        ("alpha", "Z", "9"),
        ("ascii", "\x7F", "é"),
        ("blank", "\t", "\n"),
        ("cntrl", "\x01", "a"),
        ("digit", "5", "a"),
        ("graph", "!", " "),
        ("lower", "a", "A"),
        ("print", " ", "\x01"),
        ("punct", "!", "a"),
        ("space", "\x0B", "a"),
        ("upper", "A", "a"),
        ("word", "_", "-"),
        ("xdigit", "f", "g"),
    ] {
        let pattern = format!("[[:{name}:]]");
        check(
            &pattern,
            &rust(),
            &[(inside, Some(inside)), (outside, None)],
        );
    }
    check("[]a]+", &rust(), &[("]a]", Some("]a]"))]);
    check("[^]a]", &rust(), &[("]ab", Some("b"))]);
    check("[a&b~]+", &rust(), &[("a&b~", Some("a&b~"))]);
    check("[--a]", &es(), &[("0", Some("0"))]);
    check("[^]", &es(), &[("\n", Some("\n"))]);
    check(r"[\b\-]+", &es(), &[("\x08-", Some("\x08-"))]);
    check("[[]", &es(), &[("[", Some("["))]);
    check(
        r"[\u0000-\uFFFF]",
        &es(),
        &[("\u{E000}", Some("\u{E000}")), ("😀", None)],
    );
}

#[test]
fn shorthands_keep_their_dialect() {
    check(r"\d+", &rust(), &[("x\u{663}5", Some("\u{663}5"))]);
    check(r"\d+", &es(), &[("\u{663}5", Some("5"))]);
    check(r"\w+", &rust(), &[("é_ ", Some("é_"))]);
    check(r"\w+", &es(), &[("é_ ", Some("_"))]);
    check(
        r"\s",
        &rust(),
        &[("\u{85}", Some("\u{85}")), ("\u{FEFF}", None)],
    );
    check(
        r"\s",
        &es(),
        &[("\u{85}", None), ("\u{FEFF}", Some("\u{FEFF}"))],
    );
    check(
        r"(?-u:\d\w\s)",
        &rust(),
        &[("1a\x0B", Some("1a\x0B")), ("\u{663}a ", None)],
    );
    check(r"\D\W\S", &rust(), &[("a a", Some("a a")), ("1 a", None)]);
    for options in [rust(), es()] {
        check(r"\p{L}+", &options, &[("1éa中_", Some("éa中"))]);
        check(r"\p{Lu}\p{Ll}", &options, &[("aÉé", Some("Éé"))]);
        check(r"\P{L}", &options, &[("a1", Some("1"))]);
        check(
            r"\p{General_Category=Nd}\p{gc=Letter}",
            &options,
            &[("1a", Some("1a"))],
        );
        check(r"\p{White_Space}", &options, &[("a\u{A0}", Some("\u{A0}"))]);
        check(
            r"[\p{Uppercase_Letter}\p{Decimal_Number}]+",
            &options,
            &[("a1Bc", Some("1B"))],
        );
    }
    check(r"\pL\PL", &rust(), &[("a1", Some("a1"))]);
}

#[test]
fn dot_and_its_flags() {
    check(
        ".",
        &rust(),
        &[("\n", None), ("\r", Some("\r")), ("😀", Some("😀"))],
    );
    check(
        ".",
        &flagged(rust(), "R"),
        &[("\r\n", None), ("\u{2028}", Some("\u{2028}"))],
    );
    check(".", &flagged(rust(), "s"), &[("\n", Some("\n"))]);
    check(
        ".",
        &es(),
        &[("\n\r\u{2028}\u{2029}", None), ("\u{85}", Some("\u{85}"))],
    );
    check(".", &Options::ecmascript("su"), &[("\n", Some("\n"))]);
    check(
        "a(?s:.).",
        &rust(),
        &[("a\n\n", None), ("a\nb", Some("a\nb"))],
    );
}

#[test]
fn alternation_grouping_and_priority() {
    for options in [rust(), es()] {
        check("a|ab", &options, &[("ab", Some("a"))]);
        check("ab|a", &options, &[("ab", Some("ab"))]);
        check("(?:a|b)c", &options, &[("abc", Some("bc"))]);
        check("a(|b)", &options, &[("ab", Some("a"))]);
        check("a()(?:)", &options, &[("a", Some("a"))]);
    }
    let re = compile(r"(a)(?:b)((c)|d)(?<name>e)?", &rust()).unwrap();
    assert_eq!(
        re.translation().group_names,
        [None, None, None, Some("name".into())]
    );
    let found = re.find("abc").unwrap().unwrap();
    assert_eq!(found.groups, [Some(0..1), Some(2..3), Some(2..3), None]);
    check("(?P<x>a)", &rust(), &[("a", Some("a"))]);
    check("(?<$x_1>a)", &es(), &[("a", Some("a"))]);
    // Discarding captures changes no span.
    let re = compile("((a)+)b", &rust().captures(CaptureMode::Discard)).unwrap();
    let found = re.find("aab").unwrap().unwrap();
    assert_eq!((found.span, found.groups), (0..3, vec![None, None]));
}

#[test]
fn repetition() {
    for options in [rust(), es()] {
        check("a*", &options, &[("aaab", Some("aaa")), ("b", Some(""))]);
        check("a+", &options, &[("baa", Some("aa")), ("b", None)]);
        check("ab?", &options, &[("abb", Some("ab"))]);
        check("a{2}", &options, &[("aaa", Some("aa")), ("a", None)]);
        check("a{2,}", &options, &[("aaaa", Some("aaaa"))]);
        check("a{1,3}", &options, &[("aaaa", Some("aaa"))]);
        check("a{0}", &options, &[("a", Some(""))]);
        // A lazy quantifier that cannot differ from the greedy one.
        check("a{2}?", &options, &[("aaa", Some("aa"))]);
        check("(?:ab)+", &options, &[("ababx", Some("abab"))]);
    }
    check("(?:a*)*b", &rust(), &[("aab", Some("aab"))]);
}

#[test]
fn anchors_and_modes() {
    for options in [rust(), es()] {
        check(
            "^a$",
            &options,
            &[("a", Some("a")), ("a\n", None), ("\na", None)],
        );
    }
    check(r"\Aa\z", &rust(), &[("a", Some("a")), ("ab", None)]);
    let lines = flagged(rust(), "m");
    check(
        "^b$",
        &lines,
        &[("a\nb\nc", Some("b")), ("a\rb", None), ("b\r\n", None)],
    );
    check("(?m)^b$", &rust(), &[("a\nb", Some("b"))]);
    let crlf = flagged(rust(), "mR");
    check("^b$", &crlf, &[("a\rb\r\nc", Some("b"))]);
    check("\r$", &crlf, &[("\r\n", None)]);
    let es_lines = Options::ecmascript("mu");
    check(
        "^b$",
        &es_lines,
        &[("a\u{2028}b\u{2029}", Some("b")), ("a\rb", Some("b"))],
    );
    // In ECMAScript the point between CR and LF is a line start.
    check("^\n", &es_lines, &[("\r\n", Some("\n"))]);

    for (api, on_ab, on_ba) in [
        (ApiMode::Search, true, true),
        (ApiMode::AtStart, true, false),
        (ApiMode::FullMatch, false, false),
    ] {
        let re = compile("a", &rust().api(api)).unwrap();
        assert_eq!(re.is_match("ab").unwrap(), on_ab);
        assert_eq!(re.is_match("ba").unwrap(), on_ba);
        assert!(re.is_match("a").unwrap());
    }
    // Full match takes the branch that reaches the end.
    check(
        "a|ab",
        &rust().api(ApiMode::FullMatch),
        &[("ab", Some("ab"))],
    );
}

#[test]
fn word_boundaries() {
    check(
        r"\bab\b",
        &rust(),
        &[("x ab y", Some("ab")), ("éab", None), ("abé", None)],
    );
    check(r"\bab\b", &es(), &[("éab", Some("ab")), ("xab", None)]);
    check(
        r"\Bb\B",
        &rust(),
        &[("abc", Some("b")), ("a b c", None), ("ébé", Some("b"))],
    );
    check(r"\b", &rust(), &[("", None), ("é", Some(""))]);
    check(r"\B", &rust(), &[("", Some("")), ("a", None)]);
    check(r"(?-u:\bab\b)", &rust(), &[("éab", Some("ab"))]);
    check(r"(?-u:a\B)", &rust(), &[("ab", Some("a"))]);
    check(
        r"\bs",
        &Options::ecmascript("iu"),
        &[("ſs", Some("ſ")), ("as", None), (" S", Some("S"))],
    );
    check(r"\bs", &es(), &[("ſs", Some("s"))]);
}

#[test]
fn case_insensitive() {
    let i = flagged(rust(), "i");
    check("abc", &i, &[("aBc", Some("aBc"))]);
    check("k", &i, &[("\u{212A}", Some("\u{212A}"))]);
    check("s", &i, &[("ſ", Some("ſ"))]);
    check("(?-u)k", &i, &[("\u{212A}", None), ("K", Some("K"))]);
    check("[^a-z]", &i, &[("aZſ\u{212A}1", Some("1"))]);
    check("中1", &i, &[("中1", Some("中1"))]);
    check(r"\W", &i, &[("ſk!", Some("!"))]);
    check("(?i)a(?-i)b", &rust(), &[("Ab", Some("Ab")), ("AB", None)]);
    check(
        "a(?i)b|c",
        &rust(),
        &[("aB", Some("aB")), ("C", Some("C")), ("Ab", None)],
    );
    check("(?:(?i)a)b", &rust(), &[("Ab", Some("Ab")), ("AB", None)]);
    check(
        r"\w\W",
        &Options::ecmascript("iu"),
        &[("ſk", None), ("ſ!", Some("ſ!"))],
    );
    check("[^k]", &Options::ecmascript("iu"), &[("\u{212A}kK", None)]);
    check("é", &flagged(rust(), ""), &[("É", None)]);
}

#[test]
fn iteration() {
    let all = |pattern: &str, options: &Options<'_>, text: &str| {
        compile(pattern, options)
            .unwrap()
            .find_all(text)
            .map(|v| v.into_iter().map(|m| m.span).collect::<Vec<_>>())
    };
    assert_eq!(all("a+", &rust(), "aa b a"), Ok(vec![0..2, 5..6]));
    assert_eq!(all("a*", &rust(), "baaac"), Ok(vec![0..0, 1..4, 5..5]));
    assert_eq!(all("a+", &es(), "aa b a"), Ok(vec![0..2, 5..6]));
    assert_eq!(all("a*", &es(), "baaac"), Err(RegexError::IterationDiffers));
    assert!(matches!(
        all("a", &rust().api(ApiMode::FullMatch), "a"),
        Err(RegexError::Match(MatchError::OperationNotAllowed { .. }))
    ));
    let mut small = rust();
    small.limits.max_input_bytes = 1;
    let re = compile("a", &small).unwrap();
    for error in [re.is_match("aa").unwrap_err(), re.find("aa").unwrap_err()] {
        assert_eq!(
            error,
            RegexError::Match(MatchError::LimitExceeded {
                resource: MatchResource::InputBytes,
                limit: 1
            })
        );
        assert!(error.to_string().contains("InputBytes"));
    }
    assert!(RegexError::IterationDiffers
        .to_string()
        .contains("find_all"));
    assert_eq!(re.checked().capture_names().len(), 0);
}

/// (options, pattern, code, the refused bytes)
type Refusal = (Options<'static>, &'static str, Code, &'static str);

fn refusals() -> Vec<Refusal> {
    use Code::*;
    let r = rust();
    let e = es();
    let i = flagged(rust(), "i");
    let ei = Options::ecmascript("iu");
    vec![
        (r, r"a\Gb", NotAllowed, r"\G"),
        (r, r"\Z", NotAllowed, r"\Z"),
        (r, r"\K", NotAllowed, r"\K"),
        (r, r"\X", NotAllowed, r"\X"),
        (r, r"\R", NotAllowed, r"\R"),
        (r, r"\Qa\E", NotAllowed, r"\Q"),
        (r, r"\h", NotAllowed, r"\h"),
        (r, "a(?#note)b", NotAllowed, "(?#note)"),
        (r, "(?|a)", NotAllowed, "(?|"),
        (r, r"(?-u:\p{L})", NotAllowed, r"\p{L}"),
        (e, r"(a)\1", Backreference, r"\1"),
        (r, r"(a)\12b", Backreference, r"\12"),
        (r, r"\k<n>", Backreference, r"\k<n>"),
        (r, r"\k{n}", Backreference, r"\k{n}"),
        (r, r"\g{1}", Backreference, r"\g"),
        (r, "(?P<n>a)(?P=n)", Backreference, "(?P=n)"),
        (e, "a(?=b)c", Lookahead, "(?="),
        (r, "(?!a)", Lookahead, "(?!"),
        (e, "(?<=a)b", Lookbehind, "(?<="),
        (r, "(?<!a)b", Lookbehind, "(?<!"),
        (r, "x(?>a+)", AtomicGroup, "(?>"),
        (r, "a*+", Possessive, "*+"),
        (r, "a++", Possessive, "++"),
        (e, "a?+", Possessive, "?+"),
        (r, "a{2,3}+", Possessive, "{2,3}+"),
        (e, "(?i:a)", Flag, "(?i:"),
        (r, "(?x)a", Flag, "(?x)"),
        (r, "(?U)a", Flag, "(?U)"),
        (r, "a(?R)?", Recursion, "(?R)"),
        (r, "(?1)", Recursion, "(?1)"),
        (r, "(?&name)", Recursion, "(?&name)"),
        (r, "(?P>name)", Recursion, "(?P>name)"),
        (r, "(?-1)", Recursion, "(?-1)"),
        (r, r"\g<n>", Recursion, r"\g<n>"),
        (r, "(a)?(?(1)b|c)", Conditional, "(?("),
        (r, "ba*?", Lazy, "*?"),
        (e, "a+?", Lazy, "+?"),
        (r, "a??", Lazy, "??"),
        (r, "a{1,2}?", Lazy, "{1,2}?"),
        (r, "x(a)+", CaptureInRepetition, "(a)+"),
        (e, "((?:b(a))){2}", CaptureInRepetition, "((?:b(a))){2}"),
        (r, "(?:(a)|b)*", CaptureInRepetition, "(?:(a)|b)*"),
        (e, "(?:a*)*", EmptyIteration, "*"),
        (e, "(?:|a)?", EmptyIteration, "?"),
        (e, r"(?:\b|a){0,2}", EmptyIteration, "{0,2}"),
        (r, r"a\b{start}", WordBoundaryKind, r"\b{start}"),
        (r, r"\b{end-half}", WordBoundaryKind, r"\b{end-half}"),
        (r, r"\<a", WordBoundaryKind, r"\<"),
        (r, r"a\>", WordBoundaryKind, r"\>"),
        (i, "aé", CaseFolding, "é"),
        (ei, "Σ", CaseFolding, "Σ"),
        (i, "[a-zé]", CaseFolding, "[a-zé]"),
        (i, r"\p{Lu}", CaseFolding, r"\p{Lu}"),
        (i, r"[x\p{L}]", CaseFolding, r"\p{L}"),
        (r, "x[a[b]]", ClassOperation, "[b]]"),
        (r, "[a-z&&[^aeiou]]", ClassOperation, "[a-z&&[^aeiou]]"),
        (r, "[a--b]", ClassOperation, "[a--b]"),
        (r, "[a~~b]", ClassOperation, "[a~~b]"),
        (r, "[[:nope:]]", ClassOperation, "[:nope:]]"),
        (e, r"\p{Script=Greek}", UnicodeProperty, r"\p{Script=Greek}"),
        (r, r"\p{Greek}", UnicodeProperty, r"\p{Greek}"),
        (r, r"[\p{Emoji}]", UnicodeProperty, r"\p{Emoji}"),
        (r, "a**", StackedQuantifier, "*"),
        (e, "a{2}{3}", StackedQuantifier, "{3}"),
        (r, "a+*", StackedQuantifier, "*"),
        (r, "^*", RepeatedAssertion, "*"),
        (e, r"\b+", RepeatedAssertion, "+"),
        (r, r"\A{2}", RepeatedAssertion, "{2}"),
        (r, "(?-u).", NotScalar, "."),
        (r, r"(?-u)\W", NotScalar, r"\W"),
        (r, r"(?-u)\xFF", NotScalar, r"\xFF"),
        (r, "(?-u)[^a]", NotScalar, "[^a]"),
        (r, "(?-u)[é]", NotScalar, "[é]"),
        (r, r"(?-u)[\D]", NotScalar, r"\D"),
        (e, r"\uD800", NotScalar, r"\uD800"),
        (r, r"\x{DFFF}", NotScalar, r"\x{DFFF}"),
        (e, r"[\uD800-\uDFFF]", NotScalar, r"\uD800"),
        (e, "[]", EmptyClass, "[]"),
        (e, r"a[^\s\S]", EmptyClass, r"[^\s\S]"),
        (r, "(*PRUNE)a", ControlVerb, "(*PRUNE)"),
        (r, "(?C1)a", ControlVerb, "(?C1)"),
        (r, "(?<é>a)", NotAllowed, "(?<é>"),
        (r, "(?<a.b>a)", NotAllowed, "(?<a.b>"),
        (e, r"(?<\u{41}>a)", NotAllowed, r"(?<\u{41}>"),
    ]
}

/// Malformed patterns: the code is `Syntax`, at these bytes.
fn malformed() -> Vec<(Options<'static>, &'static str, &'static str)> {
    let r = rust();
    let e = es();
    vec![
        (r, "a)", ")"),
        (r, "(a", "("),
        (r, "*a", "*"),
        (r, "a|*", "*"),
        (r, "(?i)*", "*"),
        (r, "a{", "{"),
        (r, "a{,2}", "{"),
        (r, "a{2,1}", "{2,1}"),
        (r, "a{x}", "{"),
        (r, "[a", "[a"),
        (r, "[z-a]", "z-a"),
        (r, r"[a-\d]", r"a-\d"),
        (e, r"[\d-z]", r"\d-"),
        (r, r"a\", r"\"),
        (r, r"\y", r"\y"),
        (r, r"\x4", r"\x4"),
        (r, r"\x{110000}", r"\x{110000}"),
        (r, r"\x{}", r"\x{"),
        (r, r"\u{12", r"\u{12"),
        (r, r"\0", r"\0"),
        (r, r"[\z]", r"\z"),
        (r, r"\p{L", r"\p{L"),
        (e, r"\pL", r"\p"),
        (e, "a}", "}"),
        (e, "]", "]"),
        (e, r"\a", r"\a"),
        (e, r"\-", r"\-"),
        (e, r"\A", r"\A"),
        (e, r"\c1", r"\c1"),
        (e, r"\00", r"\0"),
        (r, "(?)", "(?)"),
        (r, "(?i-)", "(?i-)"),
        (r, "(?ii)a", "(?ii"),
        (r, "(?q)", "(?q"),
        (r, "(?<1>a)", "(?<1>"),
        (e, "(?P<n>a)", "(?P"),
        (r, "(?<n>a)(?<n>b)", "(?<n>"),
    ]
}

#[test]
fn every_refusal_has_its_code_at_its_span() {
    let mut seen = BTreeSet::new();
    let all = refusals().into_iter().chain(
        malformed()
            .into_iter()
            .map(|(o, p, at)| (o, p, Code::Syntax, at)),
    );
    for (options, pattern, code, at) in all {
        let rejection = translate(pattern, &options)
            .err()
            .unwrap_or_else(|| panic!("{pattern:?} was accepted"));
        let d = &rejection.diagnostics[0];
        let got = (d.code, pattern.get(d.span.clone()).unwrap_or("<bad span>"));
        assert_eq!(got, (code, at), "{pattern:?}: {rejection}");
        assert!(!d.message.is_empty());
        assert!(d.to_string().starts_with(code.as_str()));
        seen.insert(code.as_str());
    }
    // Flags, the source limits and UTF-8 are tested below.
    let elsewhere = [
        "SFX-DIA-002",
        "SFX-DIA-024",
        "SFX-LIM-001",
        "SFX-LIM-002",
        "SFX-LIM-003",
    ];
    for code in Code::ALL {
        assert!(
            seen.contains(code.as_str()) || elsewhere.contains(&code.as_str()),
            "{} has no test",
            code.as_str()
        );
    }
    let distinct: BTreeSet<_> = Code::ALL.iter().map(|c| c.as_str()).collect();
    assert_eq!(distinct.len(), Code::ALL.len());
}

#[test]
fn host_flags() {
    let codes = |options: &Options<'_>| -> Vec<&'static str> {
        translate("a", options).err().map_or_else(Vec::new, |r| {
            r.diagnostics.iter().map(|d| d.code.as_str()).collect()
        })
    };
    for good in ["u", "imsdu", "ud"] {
        assert!(codes(&Options::ecmascript(good)).is_empty(), "{good}");
    }
    assert_eq!(codes(&Options::ecmascript("")), ["SFX-DIA-002"]);
    assert_eq!(codes(&Options::ecmascript("i")), ["SFX-DIA-002"]);
    for bad in ["ug", "uy", "uu", "uR", "ux", "uuuuuuuuuuuuuuuuuuuu"] {
        assert_eq!(codes(&Options::ecmascript(bad)), ["SFX-DIA-009"], "{bad}");
    }
    assert_eq!(codes(&Options::ecmascript("v")), ["SFX-DIA-009"]);
    assert_eq!(
        codes(&Options::ecmascript("g")),
        ["SFX-DIA-009", "SFX-DIA-002"]
    );
    assert!(codes(&flagged(rust(), "imsRu")).is_empty());
    for bad in ["x", "U", "g", "d", "ii"] {
        assert_eq!(codes(&flagged(rust(), bad)), ["SFX-DIA-009"], "{bad}");
    }
}

#[test]
fn every_problem_is_reported_not_only_the_first() {
    let rejection = compile(r"(?=a)(b)\1c*?(?>d)", &rust()).unwrap_err();
    let codes: Vec<_> = rejection.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(
        codes,
        [
            Code::Lookahead,
            Code::Backreference,
            Code::Lazy,
            Code::AtomicGroup
        ]
    );
    assert_eq!(rejection.to_string().lines().count(), 4);
    let many = compile(&r"\1".repeat(20_000), &rust()).unwrap_err();
    assert_eq!(many.diagnostics.len(), 20_000, "errors are never capped");
}

#[test]
fn budgets() {
    let one = |pattern: &str, options: &Options<'_>| {
        let rejection = compile(pattern, options).expect_err("over budget");
        (
            rejection.diagnostics[0].code,
            rejection.diagnostics[0].span.clone(),
        )
    };
    let mut o = rust();
    o.front.max_pattern_bytes = 4;
    assert!(compile("abcd", &o).is_ok());
    assert_eq!(one("abcde", &o), (Code::SourceLimit, 0..5));
    let mut o = rust();
    o.front.max_group_depth = 2;
    assert!(compile("((a))", &o).is_ok());
    assert_eq!(one("(((a)))", &o), (Code::ParseLimit, 2..3));
    let mut o = rust();
    o.front.max_nodes = 3;
    assert!(compile("a|b", &o).is_ok());
    assert_eq!(one("a|b|c", &o).0, Code::ParseLimit);
    let mut o = rust();
    o.front.max_groups = 1;
    assert_eq!(one("(a)(b)", &o), (Code::ParseLimit, 3..4));
    let mut o = rust();
    o.front.max_class_items = 3;
    assert!(compile("[ab]", &o).is_ok());
    assert!(compile("[abc]", &o).is_ok());
    assert_eq!(one("[abcd]", &o).0, Code::ParseLimit);
    let mut o = rust();
    o.front.max_total_ranges = 1;
    for pattern in ["[a][b]", r"\w", r"\b", r"[\w]", r"a[\d]", "(?m)^"] {
        assert_eq!(one(pattern, &o).0, Code::ParseLimit, "{pattern}");
    }
    assert!(compile("a{10000}", &rust()).is_ok());
    assert_eq!(one("a{10001}", &rust()), (Code::RepeatLimit, 1..8));
    assert_eq!(
        one("a{1,99999999999999999999}", &rust()).0,
        Code::RepeatLimit
    );
    // The engine's own budgets keep their identifiers and point at the node.
    assert_eq!(
        one("x(?:a{1000}){1000}", &rust()),
        (Code::Core(DiagnosticId::CompileLimit), 1..18)
    );
    let mut o = rust();
    o.limits = Limits {
        max_ast_nodes: 1,
        ..Limits::default()
    };
    assert_eq!(one("a|b", &o), (Code::Core(DiagnosticId::ParseLimit), 0..3));
    assert_eq!(
        Code::Core(DiagnosticId::CompileLimit).as_str(),
        "SFX-LIM-004"
    );
}

#[test]
fn bytes_must_be_utf8() {
    assert!(compile_bytes("é+".as_bytes(), &rust()).is_ok());
    for (bytes, span) in [
        (&b"ab\xFF"[..], 2..3),
        (b"\xC3", 0..1),
        (b"a\xED\xA0\x80", 1..2),
    ] {
        let rejection = compile_bytes(bytes, &rust()).unwrap_err();
        assert_eq!(rejection.diagnostics[0].code, Code::InvalidUtf8);
        assert_eq!(rejection.diagnostics[0].span, span, "{bytes:?}");
    }
    let mut o = rust();
    o.front.max_pattern_bytes = 2;
    let rejection = compile_bytes(b"\xFF\xFF\xFF", &o).unwrap_err();
    assert_eq!(rejection.diagnostics[0].code, Code::SourceLimit);
}

#[test]
fn diagnostics_never_echo_the_pattern() {
    let secret = "hunter2\u{202E}";
    let rejection = compile(&format!("(?={secret})"), &rust()).unwrap_err();
    assert!(!rejection.to_string().contains("hunter2"));
    assert!(!rejection.to_string().contains('\u{202E}'));
}

/// A literal and a list of words can be skipped to; an anchored pattern and
/// one that matches empty cannot. Turning the skip off changes no result.
#[test]
fn literals_and_keyword_lists_have_a_start_skip() {
    for (pattern, has) in [
        ("needle", true),
        ("cat|dog", true),
        ("[0-9]+", true),
        ("^needle", false),
        (r"\bneedle", false),
        ("a*", false),
    ] {
        let re = compile(pattern, &rust()).unwrap();
        assert_eq!(re.has_start_skip(), has, "{pattern}");
        let text = "a needle, a dog and 12 more";
        let found = re.find(text).unwrap();
        let walking = re.without_start_skip();
        assert!(!walking.has_start_skip(), "{pattern}");
        assert_eq!(walking.find(text).unwrap(), found, "{pattern}");
    }
}

/// An injected scan reaches the engine, by both routes.
#[test]
fn a_start_scan_can_be_injected() {
    let text = "hay hay needle";
    for trusted in [false, true] {
        let re = compile("needle", &rust()).unwrap();
        let re = if trusted {
            re.with_trusted_start_scan(&safex_vm::SafeScan)
        } else {
            re.with_start_scan(&safex_vm::SafeScan)
        };
        assert_eq!(re.find(text).unwrap().unwrap().span, 8..14);
    }
}
