//! SAFEX20 §9 lexical safety (CWE-1007, CWE-176): what a reviewer cannot see,
//! and what looks like something else, is refused or warned about.
//!
//! The list of dangerous characters is checked against a second source, the
//! Unicode properties in `regex-syntax`, over every code point.

use safex_lang::{compile, parse, Code, Options, Parameters, SourceLimits};

fn property(name: &str) -> Vec<(u32, u32)> {
    let hir = regex_syntax::parse(&format!(r"\p{{{name}}}")).expect("a known property");
    match hir.kind() {
        regex_syntax::hir::HirKind::Class(regex_syntax::hir::Class::Unicode(c)) => c
            .ranges()
            .iter()
            .map(|r| (u32::from(r.start()), u32::from(r.end())))
            .collect(),
        // A class of one character is written as that character.
        regex_syntax::hir::HirKind::Literal(l) => std::str::from_utf8(&l.0)
            .expect("UTF-8")
            .chars()
            .map(|c| (u32::from(c), u32::from(c)))
            .collect(),
        other => panic!("not a class: {other:?}"),
    }
}

fn members(name: &str) -> impl Iterator<Item = char> {
    property(name)
        .into_iter()
        .flat_map(|(a, b)| (a..=b).filter_map(char::from_u32))
}

/// Where a character could hide.
fn places(c: char) -> [String; 4] {
    let head = "pattern p:\n    whole text\n    ";
    [
        format!("{head}digits{c}\n"),
        format!("{head}\"a{c}b\"\n"),
        format!("{head}digits # a{c}b\n"),
        format!("{head}capture x{c}y: digits\n"),
    ]
}

#[test]
fn every_invisible_and_format_character_is_refused_everywhere() {
    let limits = SourceLimits::default();
    for name in [
        "Bidi_Control",
        "Default_Ignorable_Code_Point",
        "Cf",
        "Cc",
        "Zl",
        "Zp",
    ] {
        let mut count = 0;
        for c in members(name) {
            // Newline and tab are the two controls source may hold.
            if c == '\n' || c == '\t' {
                continue;
            }
            count += 1;
            for (place, source) in places(c).into_iter().enumerate() {
                // CR before LF is a line ending; a lone CR is tested below.
                if c == '\r' && (place == 0 || place == 2 && source.ends_with("\r\n")) {
                    continue;
                }
                // Over a megabyte of these is not needed: check a sample of
                // the huge reserved-ignorable ranges.
                if (0xE0100..0xE0FFF).contains(&u32::from(c)) && u32::from(c) % 61 != 0 {
                    continue;
                }
                let Err(e) = parse(&source, &limits) else {
                    panic!("{name}: U+{:04X} was accepted in {source:?}", u32::from(c));
                };
                assert!(
                    matches!(
                        e.0[0].code,
                        Code::LexInvisible | Code::LexControl | Code::LexByteOrderMark
                    ),
                    "U+{:04X}: {e}",
                    u32::from(c)
                );
                // The character is named by number, never echoed.
                assert!(!e.to_string().contains(c), "U+{:04X}", u32::from(c));
            }
        }
        println!("{name}: {count} code points refused");
        assert!(count > 0, "{name}");
    }
}

#[test]
fn visible_neighbours_are_allowed() {
    for c in ['a', 'é', '\u{4e2d}', '\u{1F600}', '\u{a0}', '\u{2010}'] {
        let source = format!("pattern p:\n    whole text\n    \"{c}\"\n");
        assert!(parse(&source, &SourceLimits::default()).is_ok(), "{c:?}");
    }
}

#[test]
fn escapes_express_what_source_may_not_hold() {
    let source = "pattern p:\n    whole text\n    \"\\u{202e}\\u{200b}\\u{0}\"\n";
    let p = compile(source, None, &Parameters::new(), &Options::default()).expect("escapes");
    assert_eq!(p.is_match("\u{202e}\u{200b}\u{0}"), Ok(true));
}

#[test]
fn bad_escapes() {
    for bad in [
        "\\q",
        "\\u",
        "\\u{",
        "\\u{}",
        "\\u{g}",
        "\\u{d800}",
        "\\u{110000}",
        "\\u{0000041}",
        "\\u41",
        "\\r",
    ] {
        let source = format!("pattern p:\n    whole text\n    \"{bad}\"\n");
        let e = parse(&source, &SourceLimits::default()).expect_err(bad);
        assert_eq!(e.codes(), [Code::LexEscape], "{bad}");
    }
}

fn warnings(literal: &str) -> Vec<Code> {
    let source = format!("pattern p:\n    whole text\n    \"{literal}\"\n");
    let p = compile(&source, None, &Parameters::new(), &Options::default()).expect("compiles");
    p.warnings.iter().map(|d| d.code).collect()
}

#[test]
fn confusable_literals_warn() {
    // Cyrillic a inside Latin; Greek omicron inside Latin; Armenian, Cherokee;
    // full-width and Cyrillic-only text that reads as ASCII.
    for literal in [
        "p\u{430}ypal",
        "g\u{3bf}ogle",
        "a\u{585}b",
        "\u{13aa}b",
        "\u{440}\u{430}\u{443}",
        "\u{ff41}\u{ff42}",
    ] {
        assert_eq!(warnings(literal), [Code::LexConfusable], "{literal:?}");
    }
    for literal in [
        "paypal",
        "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}",
        "\u{3bb}\u{3cc}\u{3b3}\u{3bf}\u{3c2}",
        "é",
        "\u{4e2d}a",
        "1+1",
    ] {
        assert_eq!(warnings(literal), [] as [Code; 0], "{literal:?}");
    }
}

#[test]
fn names_are_ascii_so_cannot_be_confused() {
    let source = "pattern p:\n    whole text\n    capture \u{430}: digits\n";
    let e = parse(source, &SourceLimits::default()).expect_err("Cyrillic name");
    assert_eq!(e.codes(), [Code::LexCharacter]);
}

#[test]
fn tabs_and_carriage_returns() {
    let crlf = "pattern p:\r\n    whole text\r\n    digits\r\n";
    assert!(parse(crlf, &SourceLimits::default()).is_ok());
    let lone = "pattern p:\n    whole text\r    digits\n";
    let e = parse(lone, &SourceLimits::default()).expect_err("lone CR");
    assert_eq!(e.codes(), [Code::LexControl]);
}
