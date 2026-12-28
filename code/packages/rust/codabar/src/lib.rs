//! # codabar
//!
//! Dependency-free Codabar encoder that emits shared barcode runs and paint
//! scenes through `barcode-layout-1d`.
//!
//! ## The alphabet
//!
//! Codabar knows exactly twenty symbols:
//!
//! ```text
//!   body    0 1 2 3 4 5 6 7 8 9 - $ : / . +     (16 symbols)
//!   guards  A B C D                             (4 symbols, first and last only)
//! ```
//!
//! Lowercase `a`-`d` are accepted and read as the uppercase guard. Every other
//! character, including every non-ASCII one, is an error and never a panic.
//!
//! ## Why the order of checks matters
//!
//! A Rust `str` is UTF-8, so `é` occupies *two* bytes. Slicing `&text[0..1]`
//! would cut it in half, which panics. The encoder therefore checks the
//! alphabet first; only after that is "byte position" the same thing as
//! "character position".

pub const VERSION: &str = "0.1.1";

use barcode_layout_1d::{
    layout_barcode_1d, runs_from_binary_pattern, Barcode1DRun, Barcode1DRunColor, Barcode1DRunRole,
    PaintBarcode1DOptions, RunsFromBinaryPatternOptions,
};
use paint_instructions::PaintScene;

pub use barcode_layout_1d::{
    Barcode1DLayout as Layout, Barcode1DRenderConfig as RenderConfig, Barcode1DSymbolDescriptor,
    Barcode1DSymbolLayout, Barcode1DSymbolRole,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedCodabarSymbol {
    pub ch: String,
    pub pattern: String,
    pub source_index: isize,
    pub role: Barcode1DRunRole,
}

const PATTERNS: [(&str, &str); 20] = [
    ("0", "101010011"),
    ("1", "101011001"),
    ("2", "101001011"),
    ("3", "110010101"),
    ("4", "101101001"),
    ("5", "110101001"),
    ("6", "100101011"),
    ("7", "100101101"),
    ("8", "100110101"),
    ("9", "110100101"),
    ("-", "101001101"),
    ("$", "101100101"),
    (":", "1101011011"),
    ("/", "1101101011"),
    (".", "1101101101"),
    ("+", "1011011011"),
    ("A", "1011001001"),
    ("B", "1001001011"),
    ("C", "1010010011"),
    ("D", "1010011001"),
];

fn pattern_for(ch: &str) -> Option<&'static str> {
    PATTERNS
        .iter()
        .find(|(candidate, _)| *candidate == ch)
        .map(|(_, pattern)| *pattern)
}

fn is_guard(ch: char) -> bool {
    matches!(ch, 'A'..='D')
}

/// Refuse any character outside the twenty-symbol alphabet.
///
/// This runs before anything indexes into the input. It names only the one
/// offending character, never the whole input, which may be large or private.
fn assert_alphabet(data: &str) -> Result<(), String> {
    for ch in data.chars() {
        // `to_ascii_uppercase` leaves non-ASCII characters alone, so none of
        // them can fold into the alphabet. (The Unicode `to_uppercase` can
        // turn some non-ASCII letters into ASCII ones.)
        if pattern_for(&ch.to_ascii_uppercase().to_string()).is_none() {
            return Err(format!("invalid Codabar character {:?}", ch));
        }
    }
    Ok(())
}

/// Read a `start` or `stop` option: exactly one guard, `A` if omitted.
///
/// ```text
///   None        -> 'A'
///   Some("b")   -> 'B'
///   Some("")    -> error (no guard)
///   Some("AB")  -> error (two guards)
///   Some("1")   -> error (not a guard)
/// ```
fn guard_option(role: &str, value: Option<&str>) -> Result<char, String> {
    let Some(value) = value else {
        return Ok('A');
    };
    let mut chars = value.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) if is_guard(ch.to_ascii_uppercase()) => Ok(ch.to_ascii_uppercase()),
        _ => Err(format!(
            "Codabar {role} guard must be exactly one of A, B, C, D"
        )),
    }
}

fn assert_body_chars(body: &str) -> Result<(), String> {
    for ch in body.chars() {
        let value = ch.to_string();
        if pattern_for(&value).is_none() || is_guard(ch) {
            return Err(format!("invalid Codabar body character {:?}", value));
        }
    }
    Ok(())
}

/// Turn caller input into the guarded form that gets printed, such as
/// `B40156D`.
///
/// If `data` already begins and ends with a guard it is kept as it is (the
/// `start`/`stop` options are then unused, though still validated). Otherwise
/// the chosen guards are wrapped around it.
pub fn normalize_codabar(
    data: &str,
    start: Option<&str>,
    stop: Option<&str>,
) -> Result<String, String> {
    let start = guard_option("start", start)?;
    let stop = guard_option("stop", stop)?;
    assert_alphabet(data)?;
    let normalized = data.to_ascii_uppercase();

    let mut chars = normalized.chars();
    // `next` and `next_back` consume from opposite ends, so both succeed only
    // when there are at least two characters.
    if let (Some(first), Some(last)) = (chars.next(), chars.next_back()) {
        if is_guard(first) && is_guard(last) {
            // What the iterator has left is exactly the text between them.
            assert_body_chars(chars.as_str())?;
            return Ok(normalized);
        }
    }

    assert_body_chars(&normalized)?;
    Ok(format!("{start}{normalized}{stop}"))
}

pub fn encode_codabar(
    data: &str,
    start: Option<&str>,
    stop: Option<&str>,
) -> Result<Vec<EncodedCodabarSymbol>, String> {
    let normalized = normalize_codabar(data, start, stop)?;
    // Compare positions counted in the same unit: characters with characters.
    // A normalized symbol always has at least its two guards.
    let last_index = normalized.chars().count() - 1;
    normalized
        .chars()
        .enumerate()
        .map(|(index, ch)| {
            let value = ch.to_string();
            let role = if index == 0 {
                Barcode1DRunRole::Start
            } else if index == last_index {
                Barcode1DRunRole::Stop
            } else {
                Barcode1DRunRole::Data
            };

            Ok(EncodedCodabarSymbol {
                ch: value.clone(),
                pattern: pattern_for(&value)
                    .ok_or_else(|| format!("invalid Codabar character {:?}", value))?
                    .to_string(),
                source_index: index as isize,
                role,
            })
        })
        .collect()
}

pub fn expand_codabar_runs(
    data: &str,
    start: Option<&str>,
    stop: Option<&str>,
) -> Result<Vec<Barcode1DRun>, String> {
    let encoded = encode_codabar(data, start, stop)?;
    let mut runs = Vec::new();

    for (index, entry) in encoded.iter().enumerate() {
        runs.extend(runs_from_binary_pattern(
            &entry.pattern,
            &RunsFromBinaryPatternOptions {
                source_label: entry.ch.clone(),
                source_index: entry.source_index,
                role: entry.role.clone(),
            },
        )?);

        if index < encoded.len() - 1 {
            runs.push(Barcode1DRun {
                color: Barcode1DRunColor::Space,
                modules: 1,
                source_label: entry.ch.clone(),
                source_index: entry.source_index,
                role: Barcode1DRunRole::InterCharacterGap,
            });
        }
    }

    Ok(runs)
}

pub fn layout_codabar(
    data: &str,
    start: Option<&str>,
    stop: Option<&str>,
    options: &PaintBarcode1DOptions,
) -> Result<PaintScene, String> {
    let normalized = normalize_codabar(data, start, stop)?;
    let mut layout_options = options.clone();

    if layout_options.label.is_none() {
        layout_options.label = Some(format!("Codabar barcode for {}", normalized));
    }
    if layout_options.human_readable_text.is_none() {
        layout_options.human_readable_text = Some(normalized.clone());
    }

    layout_options
        .metadata
        .insert("symbology".to_string(), "codabar".to_string());
    // The guards are read as characters, so no byte position is involved.
    layout_options
        .metadata
        .insert("start".to_string(), normalized.chars().take(1).collect());
    layout_options.metadata.insert(
        "stop".to_string(),
        normalized.chars().rev().take(1).collect(),
    );

    layout_barcode_1d(
        &expand_codabar_runs(&normalized, None, None)?,
        &layout_options,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_expands_codabar() {
        let normalized = normalize_codabar("40156", Some("B"), Some("D")).unwrap();
        assert_eq!(normalized, "B40156D");

        let runs = expand_codabar_runs("40156", Some("B"), Some("D")).unwrap();
        assert!(!runs.is_empty());
        assert_eq!(runs[0].role, Barcode1DRunRole::Start);
    }

    #[test]
    fn builds_paint_scene() {
        let scene = layout_codabar(
            "40156",
            Some("B"),
            Some("D"),
            &PaintBarcode1DOptions::default(),
        )
        .unwrap();
        assert_eq!(
            scene
                .metadata
                .as_ref()
                .and_then(|metadata| metadata.get("symbology")),
            Some(&"codabar".to_string())
        );
        assert_eq!(
            scene
                .metadata
                .as_ref()
                .and_then(|metadata| metadata.get("start")),
            Some(&"B".to_string())
        );
        assert_eq!(
            scene
                .metadata
                .as_ref()
                .and_then(|metadata| metadata.get("stop")),
            Some(&"D".to_string())
        );
    }

    /// Every entry point must answer with an error instead of panicking.
    fn assert_refused(data: &str, start: Option<&str>, stop: Option<&str>) {
        let options = PaintBarcode1DOptions::default();
        assert!(normalize_codabar(data, start, stop).is_err());
        assert!(encode_codabar(data, start, stop).is_err());
        assert!(expand_codabar_runs(data, start, stop).is_err());
        assert!(layout_codabar(data, start, stop, &options).is_err());
    }

    // The probes from issue #24142, one test each.

    #[test]
    fn refuses_non_ascii_first() {
        assert_refused("é1", None, None);
    }

    #[test]
    fn refuses_non_ascii_last() {
        assert_refused("1é", None, None);
    }

    #[test]
    fn refuses_non_ascii_after_guard() {
        assert_refused("A1é", None, None);
    }

    #[test]
    fn refuses_lone_non_ascii() {
        assert_refused("é", None, None);
    }

    #[test]
    fn refuses_non_ascii_start() {
        assert_refused("1", Some("é"), None);
        assert_refused("", Some("é"), None);
    }

    #[test]
    fn refuses_non_ascii_stop() {
        assert_refused("1", None, Some("é"));
    }

    #[test]
    fn refuses_empty_guards_with_empty_data() {
        assert_refused("", Some(""), Some(""));
    }

    #[test]
    fn refuses_guard_options_that_are_not_one_guard() {
        for bad in ["", "AB", "A1", "1", "E", " A"] {
            assert_refused("12", Some(bad), None);
            assert_refused("12", None, Some(bad));
            // Validated even when the data carries its own guards.
            assert_refused("A12B", Some(bad), None);
        }
    }

    #[test]
    fn errors_name_one_character_and_not_the_input() {
        let error = normalize_codabar("31415é92653", None, None).unwrap_err();
        assert_eq!(error, "invalid Codabar character 'é'");
    }

    #[test]
    fn non_ascii_that_uppercases_to_ascii_is_refused() {
        // U+0131 and U+017F uppercase to `I` and `S` under Unicode rules.
        assert_refused("\u{131}", None, None);
        assert_refused("\u{17f}", None, None);
    }

    #[test]
    fn lowercase_guards_are_read_as_uppercase() {
        assert_eq!(normalize_codabar("b12c", None, None).unwrap(), "B12C");
        assert_eq!(
            normalize_codabar("12", Some("d"), Some("c")).unwrap(),
            "D12C"
        );
    }

    /// The whole alphabet, with the patterns written out a second time so a
    /// slip in `PATTERNS` or in the role logic cannot agree with itself.
    #[test]
    fn full_alphabet_encodes_as_before() {
        const BODY: &str = "0123456789-$:/.+";
        const BODY_PATTERNS: [&str; 16] = [
            "101010011",
            "101011001",
            "101001011",
            "110010101",
            "101101001",
            "110101001",
            "100101011",
            "100101101",
            "100110101",
            "110100101",
            "101001101",
            "101100101",
            "1101011011",
            "1101101011",
            "1101101101",
            "1011011011",
        ];
        const GUARD_PATTERNS: [(&str, &str); 4] = [
            ("A", "1011001001"),
            ("B", "1001001011"),
            ("C", "1010010011"),
            ("D", "1010011001"),
        ];

        for (start, start_pattern) in GUARD_PATTERNS {
            for (stop, stop_pattern) in GUARD_PATTERNS {
                let text = format!("{start}{BODY}{stop}");
                let encoded = encode_codabar(BODY, Some(start), Some(stop)).unwrap();
                // Guards typed into the data give the same result.
                assert_eq!(encoded, encode_codabar(&text, None, None).unwrap());
                assert_eq!(encoded.len(), 18);

                let mut patterns = vec![start_pattern];
                patterns.extend(BODY_PATTERNS);
                patterns.push(stop_pattern);
                for (index, (symbol, ch)) in encoded.iter().zip(text.chars()).enumerate() {
                    assert_eq!(symbol.ch, ch.to_string());
                    assert_eq!(symbol.pattern, patterns[index]);
                    assert_eq!(symbol.source_index, index as isize);
                    let role = match index {
                        0 => Barcode1DRunRole::Start,
                        17 => Barcode1DRunRole::Stop,
                        _ => Barcode1DRunRole::Data,
                    };
                    assert_eq!(symbol.role, role);
                }
            }
        }
    }
}
