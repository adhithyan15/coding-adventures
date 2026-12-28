//! Examples for every row of the policy table, every shape, cap and error.

use mosaic_semantics::check_accessible_name;
use mosaic_text_ingest::{
    ingest, ingest_bytes, Category, IngestError, Limits, Origin, Overflow, Shape, Unit, Utf8,
};

fn with(shape: Shape) -> Limits {
    Limits {
        shape,
        ..Limits::default()
    }
}

fn cut(shape: Shape, max_bytes: usize, max_chars: usize) -> Limits {
    Limits {
        max_bytes,
        max_chars,
        overflow: Overflow::Truncate,
        ..with(shape)
    }
}

fn text(raw: &str, limits: &Limits) -> Result<String, IngestError> {
    ingest(raw, Origin::Remote, limits).map(|t| t.as_str().to_owned())
}

#[test]
fn each_shape_treats_white_space_its_own_way() {
    let raw = "  a \t b\r\nc\rd\u{2028}e\u{85}f\u{b}g\u{c}h\u{2029}i\u{a0} ";
    assert_eq!(
        text(raw, &with(Shape::Label)).as_deref(),
        Ok("a b c d e f g h i")
    );
    assert_eq!(
        text(raw, &with(Shape::Line)).as_deref(),
        Ok("  a   b c d e f g h i\u{a0} ")
    );
    assert_eq!(
        text(raw, &with(Shape::Block)).as_deref(),
        Ok("  a \t b\nc\nd\ne\nf\ng\nh\ni\u{a0} ")
    );
    assert_eq!(
        text("a\n\r\nb", &with(Shape::Block)).as_deref(),
        Ok("a\n\nb")
    );
}

#[test]
fn a_zero_width_space_separates_and_never_fuses() {
    for shape in [Shape::Label, Shape::Line, Shape::Block] {
        assert_eq!(
            text("new\u{200b}york", &with(shape)).as_deref(),
            Ok("new york")
        );
    }
}

#[test]
fn hints_inside_a_word_are_removed() {
    for c in [
        '\u{ad}',
        '\u{180e}',
        '\u{200e}',
        '\u{200f}',
        '\u{e0000}',
        '\u{e0041}',
        '\u{e007f}',
    ] {
        assert_eq!(
            text(&format!("a{c}b{c}"), &Limits::default()).as_deref(),
            Ok("ab"),
            "{:x}",
            u32::from(c)
        );
    }
}

/// Plain letters of any script join when a hint between them goes, exactly as
/// `pass<soft hyphen>word` does.
#[test]
fn honest_text_in_any_script_keeps_its_hints_removed() {
    for (left, right) in [
        ("pass", "word"),
        ("ин", "фор"),
        ("λό", "γος"),
        ("مر", "حبا"),
        ("של", "ום"),
        ("保", "存"),
        ("é", "é"),
        ("नम", "स"),
        ("\u{1f3f4}", "\u{1f600}"),
    ] {
        for hint in ['\u{ad}', '\u{200e}', '\u{200f}'] {
            assert_eq!(
                text(&format!("{left}{hint}{right}"), &Limits::default()),
                Ok(format!("{left}{right}")),
                "{}",
                left.escape_unicode()
            );
        }
    }
}

/// One case for each class that would form something new.
#[test]
fn each_combining_class_is_still_refused() {
    for (left, right) in [
        // Flag.
        ("\u{1f1fa}", "\u{1f1f8}"),
        // Skin tone, even on ASCII.
        ("\u{1f44d}", "\u{1f3fd}"),
        ("a", "\u{1f3fd}"),
        // Halfwidth sound mark, Thai SARA AM.
        ("\u{ff76}", "\u{ff9e}"),
        ("\u{e01}", "\u{e33}"),
        // Joined emoji.
        ("\u{1f468}\u{200d}", "\u{1f469}"),
        // Prepending sign.
        ("\u{600}", "a"),
        // Conjuncts: Devanagari, Bengali, Khmer, and through a joiner or nukta.
        ("\u{915}\u{94d}", "\u{937}"),
        ("\u{995}\u{9cd}", "\u{9b7}"),
        ("\u{1780}\u{17d2}", "\u{1780}"),
        ("\u{915}\u{94d}\u{200d}", "\u{937}"),
        ("\u{915}\u{94d}\u{93c}", "\u{937}"),
        // Hangul L+L, L+V, L+syllable, V+T, syllable+T, T+T.
        ("\u{1100}", "\u{1100}"),
        ("\u{1100}", "\u{1161}"),
        ("\u{1100}", "\u{ac00}"),
        ("\u{1161}", "\u{11a8}"),
        ("\u{ac00}", "\u{11a8}"),
        ("\u{11a8}", "\u{11a8}"),
        // Kirat Rai vowel signs, which break like Korean vowels.
        ("\u{16d67}", "\u{16d67}"),
        ("\u{1100}", "\u{16d67}"),
        // The virama the hand list first missed (Gurung Khema).
        ("\u{915}\u{1612f}", "\u{937}"),
    ] {
        for hint in ['\u{ad}', '\u{200e}', '\u{200f}'] {
            let raw = format!("{left}{hint}{right}");
            assert!(
                matches!(
                    text(&raw, &Limits::default()),
                    Err(IngestError::Forbidden {
                        category: Category::Fusion,
                        ..
                    })
                ),
                "{}",
                raw.escape_unicode()
            );
        }
        // With nothing removed, the same pair is ordinary text.
        assert!(text(&format!("{left}{right}"), &Limits::default()).is_ok());
    }
}

/// The four cases of issue #23967, and a removal that would move a mark.
#[test]
fn a_removal_that_would_change_the_text_is_refused() {
    for raw in [
        "\u{1f1fa}\u{ad}\u{1f1f8}",
        "\u{1f44d}\u{ad}\u{1f3fd}",
        "\u{1100}\u{200e}\u{1161}",
        "\u{915}\u{94d}\u{ad}\u{937}",
        "\u{1100}\u{ad}\u{ad}\u{1161}",
    ] {
        assert!(
            matches!(
                text(raw, &Limits::default()),
                Err(IngestError::Forbidden {
                    category: Category::Fusion,
                    ..
                })
            ),
            "{}",
            raw.escape_unicode()
        );
    }
    for raw in ["a\u{ad}\u{301}", "a\u{200b}\u{200d}", "\u{ad}\u{fe0f}"] {
        assert!(
            matches!(
                text(raw, &Limits::default()),
                Err(IngestError::Forbidden {
                    category: Category::Reattach,
                    ..
                })
            ),
            "{}",
            raw.escape_unicode()
        );
    }
    // With white space or ASCII between, nothing can join.
    assert_eq!(text("é \u{ad}é", &Limits::default()).as_deref(), Ok("é é"));
    assert_eq!(text("é\u{ad}t", &Limits::default()).as_deref(), Ok("ét"));
}

#[test]
fn each_refused_category_is_named() {
    let cases: &[(Category, &[char])] = &[
        (
            Category::Control,
            &[
                '\0', '\u{1}', '\u{8}', '\u{1b}', '\u{1c}', '\u{7f}', '\u{80}', '\u{9f}',
            ],
        ),
        (
            Category::BidiControl,
            &['\u{61c}', '\u{202a}', '\u{202e}', '\u{2066}', '\u{2069}'],
        ),
        (
            Category::InvisibleFormat,
            &[
                '\u{34f}',
                '\u{17b4}',
                '\u{2060}',
                '\u{2064}',
                '\u{206a}',
                '\u{feff}',
                '\u{fff9}',
                '\u{fffc}',
                '\u{1d173}',
                '\u{e0080}',
            ],
        ),
        (
            Category::Noncharacter,
            &[
                '\u{fdd0}',
                '\u{fffe}',
                '\u{ffff}',
                '\u{1fffe}',
                '\u{10ffff}',
            ],
        ),
        (
            Category::PrivateUse,
            &['\u{e000}', '\u{f8ff}', '\u{f0000}', '\u{10fffd}'],
        ),
    ];
    for &(category, chars) in cases {
        for &c in chars {
            for shape in [Shape::Label, Shape::Line, Shape::Block] {
                assert_eq!(
                    text(&format!("ab{c}"), &with(shape)),
                    Err(IngestError::Forbidden { category, at: 2 }),
                    "{:x}",
                    u32::from(c)
                );
            }
        }
    }
}

/// Every scalar value: what comes out is either a name the semantic tree also
/// takes, or one of the listed reasons why a value is looser than a name.
#[test]
fn every_scalar_value_has_a_verdict_consistent_with_the_name_rule() {
    let mut refused = 0;
    for c in (0..=0x10_FFFF).filter_map(char::from_u32) {
        let Ok(out) = text(&format!("a{c}b"), &with(Shape::Label)) else {
            refused += 1;
            continue;
        };
        if check_accessible_name(&out).is_err() {
            // Visible "format" signs, which the name rule refuses.
            assert!(
                matches!(
                    u32::from(c),
                    0x600..=0x605 | 0x6dd | 0x70f | 0x890 | 0x891 | 0x8e2 | 0x110bd | 0x110cd
                ),
                "U+{:04X}",
                u32::from(c)
            );
        }
    }
    assert!(refused > 130_000, "{refused}");
}

#[test]
fn invalid_utf8_is_refused_or_replaced() {
    let raw = b"ab\xff\xfecd\xc3";
    assert_eq!(
        ingest_bytes(raw, Origin::User, &Limits::default()),
        Err(IngestError::NotUtf8 { at: 2 })
    );
    let lossy = Limits {
        utf8: Utf8::Replace,
        ..Limits::default()
    };
    let out = ingest_bytes(raw, Origin::User, &lossy).unwrap();
    assert_eq!(out.as_str(), String::from_utf8_lossy(raw));
    // Overlong NUL and an encoded surrogate are not UTF-8.
    for bad in [&b"\xc0\x80"[..], b"\xed\xa0\x80", b"\xf4\x90\x80\x80"] {
        assert_eq!(
            ingest_bytes(bad, Origin::User, &Limits::default()),
            Err(IngestError::NotUtf8 { at: 0 })
        );
    }
}

#[test]
fn each_cap_refuses_at_one_past_and_accepts_at_the_cap() {
    let limits = Limits {
        max_input_bytes: 8,
        max_bytes: 6,
        max_chars: 4,
        ..Limits::default()
    };
    assert_eq!(text("abcd", &limits).as_deref(), Ok("abcd"));
    assert_eq!(text("ééé", &limits).as_deref(), Ok("ééé"));
    assert_eq!(
        text("abcde", &limits),
        Err(IngestError::TooLong {
            unit: Unit::Chars,
            limit: 4
        })
    );
    assert_eq!(
        text("éééa", &limits),
        Err(IngestError::TooLong {
            unit: Unit::Bytes,
            limit: 6
        })
    );
    assert_eq!(
        text("123456789", &limits),
        Err(IngestError::InputTooLong { limit: 8 })
    );
}

#[test]
fn a_cap_does_not_hide_a_refused_character() {
    let limits = cut(Shape::Line, 2, 2);
    assert!(matches!(
        text("abcdef\u{202e}", &limits),
        Err(IngestError::Forbidden { at: 6, .. })
    ));
}

#[test]
fn truncation_is_flagged_and_keeps_characters_whole() {
    for (raw, max_bytes, max_chars, want) in [
        ("abc", 2, 9, "ab"),
        ("abc", 9, 2, "ab"),
        ("aé", 2, 9, "a"),
        // A letter and its accent stay together.
        ("ae\u{301}", 9, 2, "a"),
        // A family emoji is one thing.
        ("a\u{1f468}\u{200d}\u{1f469}", 9, 9, "a"),
        // A thumb and its skin tone.
        ("a\u{1f44d}\u{1f3fd}", 8, 9, "a"),
        // A flag is two letters, and two flags cut between them.
        (
            "\u{1f1fa}\u{1f1f8}\u{1f1eb}\u{1f1f7}",
            12,
            9,
            "\u{1f1fa}\u{1f1f8}",
        ),
        // Hangul jamo.
        ("a\u{1100}\u{1161}", 4, 9, "a"),
        // One cluster too large for the cap leaves nothing.
        ("e\u{301}", 1, 9, ""),
        ("abc", 0, 9, ""),
    ] {
        let out = ingest(raw, Origin::User, &cut(Shape::Line, max_bytes, max_chars)).unwrap();
        assert_eq!(out.as_str(), want, "{}", raw.escape_unicode());
        assert!(out.truncated());
    }
    // A label cut before a word does not keep the space.
    let out = ingest("ab cd", Origin::User, &cut(Shape::Label, 3, 9)).unwrap();
    assert_eq!((out.as_str(), out.truncated()), ("ab", true));
}

#[test]
fn an_empty_result_is_a_value() {
    for raw in ["", "\u{ad}", "\u{e0041}"] {
        assert_eq!(text(raw, &Limits::default()).as_deref(), Ok(""));
    }
    assert_eq!(text(" \r\n ", &with(Shape::Label)).as_deref(), Ok(""));
}

#[test]
fn the_tag_and_the_limits_travel_with_the_text() {
    for origin in [Origin::User, Origin::Remote] {
        let out = ingest("secret", origin, &Limits::default()).unwrap();
        assert_eq!(out.origin(), origin);
        assert_eq!(out.limits(), Limits::default());
        assert!(!format!("{out:?}").contains("secret"));
    }
}

#[test]
fn errors_say_why_without_saying_what() {
    for (error, words) in [
        (
            ingest("hunter2\0", Origin::User, &Limits::default()).unwrap_err(),
            "text holds a control character at byte 7",
        ),
        (
            ingest_bytes(b"hunter2\xff", Origin::User, &Limits::default()).unwrap_err(),
            "input is not UTF-8 at byte 7",
        ),
        (
            IngestError::InputTooLong { limit: 4 },
            "input is longer than 4 bytes",
        ),
        (
            IngestError::TooLong {
                unit: Unit::Chars,
                limit: 4,
            },
            "text is longer than 4 characters",
        ),
        (IngestError::OutOfMemory, "no memory for the text"),
    ] {
        assert_eq!(error.to_string(), words);
    }
}
