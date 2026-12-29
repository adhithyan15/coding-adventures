//! Hostile and valid-CSS corpus, plus seeded property tests (issue #23118).
//!
//! CWE-248 (uncaught exception). The property under test is simple: for *any*
//! input, tokenizing returns `Ok` or `Err`; it never panics. Randomness comes
//! from a fixed-seed generator, so every run checks the same inputs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used)]

use coding_adventures_css_lexer::{decode_css_escapes, try_tokenize_css};
use lexer::token::{Token, TokenType};

/// Every input from the issue and from the hex table in its comment, with
/// whether it is CSS this lexer must accept.
const CWE_248_CORPUS: &[(&[u8], bool)] = &[
    (b".a\\:b{color:red;}", true),
    (".é{color:red;}".as_bytes(), true),
    (b"a{b:\"", false),
    (b"p{content:'abc}", false),
    (b"p{color:red;} `", false),
    (b"p{color:red;} $", false),
    (b"a{x:?;}", false),
    (b"@", false),
    ("p{color:#é1;}".as_bytes(), true),
    (b"\xef\xbb\xbfa{c:d;}", true),
    (b"a{c:d;}\x0c", true),
    (b"a{c:\\9;}", true),
    (b"a{margin:0 0 0 0\\9;}", true),
    (b"a{c:#{x};}", false),
    // Escapes that are not escapes, and bytes that are not UTF-8.
    (b"\\", false),
    (b"a\\", false),
    (b"a\\\nb", false),
    (b"a\\\x0cb", false),
    (b"\xff\xfe\x00", false),
    (b"a\x00", false),
    (b"a{}\xc3", true), // lossy decoding gives U+FFFD, an identifier
];

fn tokens(source: &str) -> Vec<(TokenType, String, String)> {
    let all: Vec<Token> = try_tokenize_css(source).unwrap_or_else(|e| panic!("{source:?}: {e}"));
    all.iter()
        .filter(|t| t.type_ != TokenType::Eof)
        .map(|t| {
            (
                t.type_,
                t.type_name.clone().unwrap_or_default(),
                t.value.clone(),
            )
        })
        .collect()
}

#[test]
fn cwe_248_corpus_returns_and_accepts_the_valid_css() {
    for (bytes, valid) in CWE_248_CORPUS {
        let source = String::from_utf8_lossy(bytes);
        let result = try_tokenize_css(&source);
        assert_eq!(result.is_ok(), *valid, "{source:?}: {result:?}");
    }
}

/// Each identifier-like construct is a single token of the right kind.
#[test]
fn escapes_and_non_ascii_form_single_tokens() {
    for (source, kind) in [
        ("md\\:flex", "IDENT"),
        ("é", "IDENT"),
        ("日本語", "IDENT"),
        ("\\31 23", "IDENT"),
        ("\\000031x", "IDENT"),
        ("\\31\r\nx", "IDENT"),
        ("-\\:x", "IDENT"),
        ("\\9", "IDENT"),
        ("a\\(b", "IDENT"),
        ("--é\\:x", "CUSTOM_PROPERTY"),
        ("@\\6D edia", "AT_KEYWORD"),
        ("@é", "AT_KEYWORD"),
        ("#é1", "HASH"),
        ("#\\31 23", "HASH"),
        ("é(", "FUNCTION"),
        ("r\\67 b(", "FUNCTION"),
        ("10px\\9", "DIMENSION"),
        ("0\\9", "DIMENSION"),
        ("2é", "DIMENSION"),
    ] {
        let found = tokens(source);
        assert_eq!(found.len(), 1, "{source:?}: {found:?}");
        let (token_type, type_name, value) = &found[0];
        let name = if type_name.is_empty() {
            format!("{token_type:?}")
        } else {
            type_name.clone()
        };
        assert!(
            name.replace('_', "")
                .eq_ignore_ascii_case(&kind.replace('_', ""))
                || (kind == "IDENT" && *token_type == TokenType::Name),
            "{source:?} lexed as {name}, expected {kind}"
        );
        assert_eq!(value, source, "the lexer keeps escapes as written");
    }
}

#[test]
fn form_feed_separates_tokens_like_a_space() {
    assert_eq!(tokens("a\u{c}b\u{c}{\u{c}}"), tokens("a b { }"));
}

#[test]
fn one_byte_order_mark_is_stripped() {
    let plain = try_tokenize_css("a{c:d;}").unwrap();
    assert_eq!(try_tokenize_css("\u{feff}a{c:d;}").unwrap(), plain);
    // A second mark is an ordinary non-ASCII code point.
    assert_eq!(tokens("\u{feff}\u{feff}a")[0].2, "\u{feff}a");
}

#[test]
fn escapes_decode_to_code_points() {
    for (written, decoded) in [
        ("plain", "plain"),
        ("md\\:flex", "md:flex"),
        ("\\31 23", "123"),
        ("\\31  x", "1 x"),
        ("\\31\tx", "1x"),
        ("\\31\nx", "1x"),
        ("\\31\u{c}x", "1x"),
        ("\\31\r\nx", "1x"),
        ("\\31\rx", "1x"),
        ("\\0000e9x", "éx"),
        ("\\00003Aflex", ":flex"),
        ("\\1F600", "\u{1f600}"),
        ("\\0", "\u{fffd}"),
        ("\\d800", "\u{fffd}"),
        ("\\110000", "\u{fffd}"),
        ("\\ffffff", "\u{fffd}"),
        ("\\é", "é"),
        ("\\\\", "\\"),
        ("a\\", "a\\"),
        ("a\\\nb", "a\\\nb"),
        ("a\\\rb", "a\\\rb"),
        ("a\\\u{c}b", "a\\\u{c}b"),
        ("a\\\u{0}b", "a\u{fffd}b"),
    ] {
        assert_eq!(decode_css_escapes(written), decoded, "{written:?}");
    }
}

/// SplitMix64: a small, seeded, portable generator.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

/// Pieces that are likely to sit on a boundary between tokens.
const PIECES: &[&[u8]] = &[
    b"a", b"Z", b"0", b"9", b"-", b"--", b"_", b"\\", b"\\3A", b" ", b"\t", b"\n", b"\r", b"\x0c",
    b"\x00", b"\"", b"'", b"/*", b"*/", b"url(", b"(", b")", b"{", b"}", b"[", b"]", b":", b";",
    b".", b"#", b"@", b"$", b"`", b"?", b"%", b"+", b"!", b"<!--", b"-->", b"U+", b"e",
    b"\xef\xbb\xbf", b"\xc3\xa9", b"\xe2\x80\xa8", b"\xf0\x9f\x98\x80", b"\xff", b"\xc3",
];

fn check_total(bytes: &[u8]) {
    let source = String::from_utf8_lossy(bytes);
    if let Ok(found) = try_tokenize_css(&source) {
        assert_eq!(
            found.iter().filter(|t| t.type_ == TokenType::Eof).count(),
            1
        );
        assert_eq!(found.last().map(|t| t.type_), Some(TokenType::Eof));
    }
    let _ = decode_css_escapes(&source);
}

#[test]
fn cwe_248_any_bytes_tokenize_or_error() {
    let mut random = Seeded(23_118);
    for _ in 0..200 {
        let length = random.below(24);
        let bytes: Vec<u8> = (0..length).map(|_| random.next() as u8).collect();
        check_total(&bytes);
    }
    for _ in 0..600 {
        let mut bytes = Vec::new();
        for _ in 0..random.below(14) {
            bytes.extend_from_slice(PIECES[random.below(PIECES.len())]);
        }
        check_total(&bytes);
    }
}

/// Any string, written with hex escapes, is one identifier that decodes back.
#[test]
fn property_escaped_identifiers_round_trip() {
    let mut random = Seeded(9);
    for _ in 0..120 {
        let name: String = (0..1 + random.below(6))
            .filter_map(|_| {
                let bound = [0x80, 0x3000, 0x11_0000][random.below(3)];
                char::from_u32(1 + random.below(bound - 1) as u32)
            })
            .collect();
        if name.is_empty() {
            continue;
        }
        let written: String = name
            .chars()
            .map(|c| format!("\\{:x} ", u32::from(c)))
            .collect();
        let found = tokens(&written);
        assert_eq!(found.len(), 1, "{written:?}: {found:?}");
        assert_eq!(decode_css_escapes(&found[0].2), name, "{written:?}");
    }
}

/// CWE-1333. In a backtracking engine these took exponential time, because a
/// hex escape could end after any digit. Rust's engine never backtracks, but
/// the grammar is shared, so the input stays in every port's corpus.
#[test]
fn cwe_1333_many_hex_escapes_before_a_failure_return() {
    for prefix in ["", "@", "#", "--", "1"] {
        for unit in ["\\aaaaaa", "\\aaaaaa ", "\\111111"] {
            let source = format!("{prefix}{}$(", unit.repeat(1_000));
            assert!(try_tokenize_css(&source).is_err(), "{prefix:?} {unit:?}");
        }
    }
}

/// Where a hex escape ends does not change which token it belongs to.
#[test]
fn hex_escapes_of_every_length_stay_in_one_token() {
    for digits in 1..=8 {
        for tail in ["", "x", " x", "\r\nx", "1"] {
            for prefix in ["", "#", "@", "--a", "1"] {
                let source = format!("{prefix}\\{}{tail}", &"31313131"[..digits]);
                // A unit cannot hold a bare digit, so a seventh one splits it.
                if prefix == "1" && digits + usize::from(tail == "1") > 6 {
                    continue;
                }
                // Whitespace ends a token unless the escape consumes it.
                if digits > 6 && tail.starts_with([' ', '\r']) {
                    continue;
                }
                assert_eq!(tokens(&source).len(), 1, "{source:?}");
            }
        }
    }
}
