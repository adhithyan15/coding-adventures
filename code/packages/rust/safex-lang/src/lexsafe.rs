//! # Lexical safety (SAFEX20 §3, CWE-1007 and CWE-176)
//!
//! A pattern must not **read** one way and **match** another. Unicode offers
//! three ways to break that:
//!
//! 1. **Bidirectional controls** reorder what a screen shows (the "Trojan
//!    Source" attack).
//! 2. **Invisible characters** (zero-width space, soft hyphen, variation
//!    selectors, tag characters) are there but cannot be seen.
//! 3. **Look-alikes**: Cyrillic `а` is drawn like Latin `a`.
//!
//! The first two are **refused** anywhere in source; inside a literal they can
//! be written as `\u{…}`, which a reader sees. Look-alikes are legitimate text
//! in other languages, so they **warn** instead.
//!
//! ## What is scanned
//!
//! Everything, comments included, before the lexer runs. The scan is one
//! forward pass and stops after [`MAX_REPORTED`] problems.

use crate::diag::{Code, Diagnostic, Span};

/// The most lexical-safety problems one source reports.
pub const MAX_REPORTED: usize = 16;

/// Characters that are none of the above and yet draw as nothing: the empty
/// Braille pattern, the blank musical and Egyptian signs, the Khitan filler.
pub const BLANK: &[(u32, u32)] = &[
    (0x2800, 0x2800),
    (0x13441, 0x13442),
    (0x16FE4, 0x16FE4),
    (0x1D159, 0x1D159),
];

/// The bidirectional controls (`Bidi_Control`).
pub const BIDI_CONTROLS: &[(u32, u32)] = &[
    (0x061C, 0x061C),
    (0x200E, 0x200F),
    (0x202A, 0x202E),
    (0x2066, 0x2069),
];

/// `Default_Ignorable_Code_Point`, from Unicode's DerivedCoreProperties.
pub const DEFAULT_IGNORABLE: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),
    (0x034F, 0x034F),
    (0x061C, 0x061C),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180F),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x206F),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFEFF, 0xFEFF),
    (0xFFA0, 0xFFA0),
    (0xFFF0, 0xFFF8),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0000, 0xE0FFF),
];

/// Format characters (general category `Cf`) that are not already
/// default-ignorable.
pub const OTHER_FORMAT: &[(u32, u32)] = &[
    (0x0600, 0x0605),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
];

fn within(table: &[(u32, u32)], c: char) -> bool {
    let c = c as u32;
    table.iter().any(|&(low, high)| low <= c && c <= high)
}

/// Is `c` a bidirectional control, a default-ignorable or a format character?
pub fn is_invisible(c: char) -> bool {
    within(BIDI_CONTROLS, c)
        || within(DEFAULT_IGNORABLE, c)
        || within(OTHER_FORMAT, c)
        || within(BLANK, c)
}

/// U+2028 and U+2029, which some editors draw as line breaks.
pub fn is_line_separator(c: char) -> bool {
    matches!(c, '\u{2028}' | '\u{2029}')
}

/// The first pass over the source: refuse characters that must not appear raw.
pub(crate) fn scan(source: &str) -> Vec<Diagnostic> {
    crate::work::tick(source.len());
    let mut found = Vec::new();
    let mut chars = source.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let span = Span {
            start: at,
            end: at + c.len_utf8(),
        };
        let code = if c == '\u{FEFF}' && at == 0 {
            Some((Code::LexByteOrderMark, "a byte-order mark is not allowed"))
        } else if is_invisible(c) {
            Some((
                Code::LexInvisible,
                "an invisible or bidirectional character is not allowed; write it as \\u{…} \
                 inside a literal",
            ))
        } else if c == '\r' {
            match chars.peek() {
                Some((_, '\n')) => None,
                _ => Some((Code::LexControl, "a carriage return without a line feed")),
            }
        } else if is_line_separator(c) || (c.is_control() && c != '\n' && c != '\t') {
            Some((
                Code::LexControl,
                "a control character or line separator is not allowed; write it as \\u{…} \
                 inside a literal",
            ))
        } else {
            None
        };
        if let Some((code, message)) = code {
            found.push(Diagnostic::new(
                code,
                span,
                format!("U+{:04X}: {message}", c as u32),
            ));
            if found.len() >= MAX_REPORTED {
                break;
            }
        }
    }
    found
}

/// The script of a letter, coarsely: only the scripts whose letters imitate
/// each other are told apart.
fn script(c: char) -> Option<&'static str> {
    Some(match c as u32 {
        0x41..=0x5A | 0x61..=0x7A | 0xC0..=0xD6 | 0xD8..=0xF6 | 0xF8..=0x24F => "Latin",
        0x370..=0x3FF | 0x1F00..=0x1FFF => "Greek",
        0x400..=0x52F => "Cyrillic",
        0x530..=0x58F => "Armenian",
        0x13A0..=0x13FF | 0xAB70..=0xABBF => "Cherokee",
        _ => return None,
    })
}

/// Characters outside ASCII that are commonly drawn like an ASCII character,
/// whatever surrounds them.
fn looks_like_ascii(c: char) -> bool {
    matches!(c as u32,
        // no-break and typographic spaces
        0x00A0 | 0x1680 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000
        // dashes, minus, quotes, primes, slashes
        | 0x2010..=0x2015 | 0x2212 | 0x2018..=0x201F | 0x2032 | 0x2035 | 0x2044 | 0x2215
        // fullwidth forms and mathematical alphanumerics
        | 0xFF01..=0xFF5E | 0x1D400..=0x1D7FF
        // Cyrillic and Greek letters identical to Latin ones
        | 0x0430 | 0x0435 | 0x043E | 0x0440 | 0x0441 | 0x0443 | 0x0445 | 0x0455 | 0x0456
        | 0x0458 | 0x04BB | 0x0501 | 0x051B | 0x051D
        | 0x0410 | 0x0412 | 0x0415 | 0x041A | 0x041C | 0x041D | 0x041E | 0x0420 | 0x0421
        | 0x0422 | 0x0425
        | 0x0391 | 0x0392 | 0x0395 | 0x0396 | 0x0397 | 0x0399 | 0x039A | 0x039C | 0x039D
        | 0x039F | 0x03A1 | 0x03A4 | 0x03A5 | 0x03A7 | 0x03BF
    )
}

/// Why a literal could mislead a reader, or `None`.
///
/// A literal wholly in one non-Latin script (`"привет"`) is ordinary text; its
/// look-alike letters only matter when it also has ASCII letters, or is made
/// of nothing but look-alikes (`"а"`).
pub(crate) fn confusable(text: &str) -> Option<String> {
    if text.chars().any(|c| c.is_whitespace() && !c.is_ascii()) {
        return Some("holds a space that is not the ordinary space".to_owned());
    }
    let mut scripts: Vec<&str> = Vec::new();
    for s in text.chars().filter_map(script) {
        if !scripts.contains(&s) {
            scripts.push(s);
        }
    }
    if scripts.len() > 1 {
        return Some(format!("mixes the {} scripts", scripts.join(" and ")));
    }
    let letters = text.chars().filter(|&c| script(c).is_some()).count();
    let alikes = text.chars().filter(|&c| looks_like_ascii(c)).count();
    let other_script = scripts.first().is_some_and(|&s| s != "Latin");
    if alikes > 0 && (!other_script || alikes == letters) {
        let c = text.chars().find(|&c| looks_like_ascii(c))?;
        return Some(format!(
            "holds U+{:04X}, which looks like an ASCII character",
            c as u32
        ));
    }
    None
}
