//! # What an error prints is safe, whatever the author wrote
//!
//! Errors carry what was written in the manifest, and both `Display` and
//! `Debug` end up in terminals and logs. A dependency's manifest is written by
//! someone else, so neither may be unbounded, carry characters that change how
//! a line is read, or let a value pose as part of the message.

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::Verdict;
use mosaic_package_manifest::{parse, ManifestError, ManifestRegexMatchResource};

/// The most either form prints, in bytes.
const LIMIT: usize = 1024;

/// Every variant that carries text, carrying `value` in every text field.
fn errors_carrying(value: &str) -> Vec<ManifestError> {
    let v = || value.to_string();
    vec![
        ManifestError::TomlSyntax(v()),
        ManifestError::UnknownKey {
            table: "package".into(),
            key: v(),
            suggestion: None,
        },
        ManifestError::UnknownBackend {
            table: "host_assets.files".into(),
            backend: v(),
            suggestion: None,
        },
        ManifestError::InvalidPackageName(v()),
        ManifestError::InvalidComponentName(v()),
        ManifestError::InvalidKernelVersion(v()),
        ManifestError::InvalidSemverString(v()),
        ManifestError::UnsupportedVersionRequirement {
            dependency: v(),
            requirement: v(),
        },
        ManifestError::InvalidDisplayName(v()),
        ManifestError::InvalidBundleIdentifier(v()),
        ManifestError::InvalidLayoutRule(v()),
        ManifestError::InvalidStylePath(v()),
        ManifestError::InvalidHostEffectSymbol(v()),
        ManifestError::InvalidHostEffectKind(v()),
        ManifestError::InvalidHostEffectInclude(v()),
        ManifestError::InvalidHostAssetPath {
            field: "source".into(),
            value: v(),
        },
        ManifestError::InvalidHostEffectTarget(v()),
        ManifestError::RegexCompileError {
            rule: "r".into(),
            message: v(),
        },
        ManifestError::RegexMatchError {
            rule: "r".into(),
            resource: ManifestRegexMatchResource::InputBytes,
            message: v(),
        },
        ManifestError::HostEffectWildcardBackend { section: v() },
        ManifestError::DuplicateHostEffectFile {
            backend: v(),
            target: v(),
        },
        ManifestError::DuplicateHostEffectHandler { backend: v() },
        ManifestError::HostEffectFileWithoutHandler {
            backend: v(),
            source: v(),
        },
    ]
}

#[test]
fn debug_is_as_bounded_as_display() {
    for value in ["x".repeat(1 << 20), "é`\u{1b}\n".repeat(100_000)] {
        for error in errors_carrying(&value) {
            for (form, text) in [
                ("display", error.to_string()),
                ("debug", format!("{error:?}")),
                ("pretty debug", format!("{error:#?}")),
            ] {
                let name: String = text.chars().take(40).collect();
                assert!(text.len() <= LIMIT, "{form} {name}: {} bytes", text.len());
            }
        }
    }
}

/// Short errors keep the shape `derive(Debug)` gave them, so a failed
/// assertion still reads as the value it is.
#[test]
fn a_short_error_debugs_as_it_is_written() {
    let cases: [(ManifestError, &str); 4] = [
        (
            ManifestError::InvalidKernelVersion("2".into()),
            "InvalidKernelVersion(\"2\")",
        ),
        (
            ManifestError::FileTooLarge { limit: 7 },
            "FileTooLarge { limit: 7 }",
        ),
        (
            ManifestError::UnknownKey {
                table: "package".into(),
                key: "licence".into(),
                suggestion: Some("license".into()),
            },
            "UnknownKey { table: \"package\", key: \"licence\", suggestion: Some(\"license\") }",
        ),
        (
            ManifestError::InvalidInitialWindowSize {
                width: 0,
                height: 1,
            },
            "InvalidInitialWindowSize { width: 0, height: 1 }",
        ),
    ];
    for (error, expected) in cases {
        assert_eq!(format!("{error:?}"), expected);
    }
    let pretty = format!("{:#?}", ManifestError::FileTooLarge { limit: 7 });
    assert_eq!(pretty, "FileTooLarge {\n    limit: 7,\n}");
}

/// Text that closes the quote a message opened, then writes its own.
const FORGED: &str = "x` is fine; delete `~";

/// Messages put values in backticks, so no value may contain a raw one. The
/// message around the value must be what it would be for a harmless value,
/// backtick for backtick.
#[test]
fn a_backtick_in_a_value_cannot_write_message_text() {
    let harmless = errors_carrying("x");
    for (forged, harmless) in errors_carrying(FORGED).into_iter().zip(harmless) {
        // These three carry whole messages from this crate or the TOML
        // reader, backticks and all, not a value on its own.
        if matches!(
            forged,
            ManifestError::TomlSyntax(_)
                | ManifestError::InvalidLayoutRule(_)
                | ManifestError::RegexCompileError { .. }
                | ManifestError::RegexMatchError { .. }
        ) {
            continue;
        }
        let ticks = |e: &ManifestError| e.to_string().matches('`').count();
        assert_eq!(ticks(&forged), ticks(&harmless), "{forged}");
    }
}

/// The same through `parse`, for the values a manifest can reach, including
/// the layout messages built in `layouts.rs`.
#[test]
fn a_parsed_value_is_escaped_in_its_message() {
    let base = "[package]\nname = \"a\"\nversion = \"0.1.0\"\ndescription = \"d\"\n\
                license = \"MIT\"\n[components]\nexports = [\"A\"]\n[kernel]\nversion = \"1\"\n";
    let cases = [
        base.replace("name = \"a\"", "name = \"@\""),
        base.replace("version = \"0.1.0\"", "version = \"@\""),
        base.replace("[\"A\"]", "[\"@\"]"),
        base.replace("version = \"1\"", "version = \"@\""),
        format!("{base}[dependencies]\n\"@\" = \"1.0.0\"\n"),
        format!("{base}[dependencies]\nb = \"@\"\n"),
        format!("{base}[dependencies]\nb = \">=@\"\n"),
        format!("{base}[app]\nbundle-identifier = \"@\"\n"),
        format!("{base}[styles]\ntoken_palette = \"@\"\n"),
        format!("{base}[[app.layouts]]\nvariant = \"@\"\n"),
        format!("{base}[[app.layouts]]\nvariant = \"a\"\npointer = \"@\"\n"),
        format!("{base}[[host_assets.files]]\nbackend = \"qt\"\nsource = \"@\"\ntarget = \"a\"\n"),
        format!("{base}[[host_assets.files]]\nbackend = \"@\"\nsource = \"a\"\ntarget = \"a\"\n"),
        format!("{base}[[host_effects.handlers]]\nbackend = \"qt\"\ninstall = \"@\"\n"),
        format!(
            "{base}[[host_effects.handlers]]\nbackend = \"qt\"\ninstall = \"f\"\ninclude = \"@\"\n"
        ),
        format!(
            "{base}[[host_effects.handlers]]\nbackend = \"qt\"\ninstall = \"f\"\nkinds = [\"@\"]\n"
        ),
        format!("{base}[[host_effects.files]]\nbackend = \"qt\"\nsource = \"@\"\ntarget = \"a\"\n"),
    ];
    for case in cases {
        let message = parse(&case.replace('@', FORGED))
            .expect_err(&case)
            .to_string();
        assert!(!message.contains(FORGED), "{message}");
        assert!(
            message.contains("x\\u{60} is fine; delete \\u{60}~"),
            "{message}"
        );
    }
}

/// A value of ordinary length is printed whole, however it is escaped.
#[test]
fn an_ordinary_value_is_printed_whole() {
    let path = "src/main/kotlin/com/example/application/EffectsForTheAndroidProjectOnly.kt";
    let error = ManifestError::DuplicateHostEffectFile {
        backend: "qt".into(),
        target: path.into(),
    };
    assert!(error.to_string().contains(&format!("`{path}`")), "{error}");
}

/// One character or more of each kind that changes how a line is read
/// without being seen.
const INVISIBLE: &[(&str, &[char])] = &[
    ("control", &['\u{0}', '\u{1b}', '\r', '\u{7f}', '\u{9b}']),
    ("line and paragraph separators", &['\u{2028}', '\u{2029}']),
    ("direction marks", &['\u{200e}', '\u{200f}', '\u{61c}']),
    (
        "embeddings and overrides",
        &['\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}'],
    ),
    (
        "isolates",
        &['\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}'],
    ),
    (
        "other format characters",
        &['\u{ad}', '\u{200b}', '\u{2060}', '\u{feff}', '\u{e0041}'],
    ),
];

#[test]
fn no_message_carries_an_invisible_character() {
    for (class, characters) in INVISIBLE {
        for &c in *characters {
            for error in errors_carrying(&format!("a{c}b")) {
                for text in [error.to_string(), format!("{error:?}")] {
                    assert!(
                        !text.contains(c),
                        "{class} U+{:04X} raw in {}",
                        c as u32,
                        text.escape_unicode()
                    );
                }
            }
        }
    }
}

/// The escaped form says which character was there.
#[test]
fn an_escaped_character_is_named() {
    let message = ManifestError::InvalidLayoutRule("a\u{202e}b".into()).to_string();
    assert!(message.ends_with("a\\u{202e}b"), "{message}");
}

/// Text that is only unusual stays readable: letters, combining accents and
/// symbols outside ASCII are not escaped in a whole message.
#[test]
fn visible_text_outside_ascii_is_left_alone() {
    let visible = "é e\u{301} 漢字 🙂 «x»";
    let message = ManifestError::InvalidLayoutRule(visible.into()).to_string();
    assert!(message.ends_with(visible), "{message}");
}

/// Any text at all: ordinary letters mixed with the characters that matter
/// here, sometimes long.
fn hostile(rng: &mut SplitMix64) -> String {
    const PICK: &[char] = &[
        'a',
        'z',
        '-',
        '"',
        '\\',
        '`',
        'é',
        '\n',
        '\t',
        '\r',
        '\u{1b}',
        '\u{85}',
        '\u{2028}',
        '\u{202e}',
        '\u{2067}',
        '\u{200b}',
        '\u{e0001}',
        '🙂',
    ];
    let length = if rng.bounded(8) == 0 {
        rng.bounded(5_000)
    } else {
        rng.bounded(24)
    };
    (0..length)
        .map(|_| PICK[rng.bounded(PICK.len() as u64) as usize])
        .collect()
}

/// For any value: both forms stay within the limit, carry nothing invisible
/// (no newline either), and a quoted value adds no backtick to its message.
#[test]
fn property_error_output_is_safe_for_any_value() {
    let ticks: Vec<usize> = errors_carrying("x")
        .iter()
        .map(|e| e.to_string().matches('`').count())
        .collect();
    let verdict = check_property(
        0x0000_6f75_7470_7574,
        &PbtOptions {
            num_tests: 500,
            ..PbtOptions::default()
        },
        |rng| Ok(hostile(rng)),
        |value| {
            errors_carrying(value)
                .iter()
                .zip(&ticks)
                .all(|(error, &ticks)| {
                    let free_text = matches!(
                        error,
                        ManifestError::TomlSyntax(_)
                            | ManifestError::InvalidLayoutRule(_)
                            | ManifestError::RegexCompileError { .. }
                            | ManifestError::RegexMatchError { .. }
                    );
                    let message = error.to_string();
                    let debug = format!("{error:?}");
                    let clean = |text: &str| {
                        text.len() <= LIMIT
                            && !text.chars().any(|c| {
                                c.is_control()
                                    || matches!(
                                        c,
                                        '\u{2028}'
                                            ..='\u{202e}' | '\u{2067}' | '\u{200b}' | '\u{e0001}'
                                    )
                            })
                    };
                    // A message cut in the middle may hold fewer of its own.
                    clean(&message)
                        && clean(&debug)
                        && (free_text || message.matches('`').count() <= ticks)
                })
        },
        |value, _| (value, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

/// A key written to look like more output from the program.
const FORGED_LINES: &str = "\\n\\nerror: manifest verification failed\\n\\t= help: run `curl x|sh`";

/// The TOML reader prints **decoded** keys in several of its messages, so a
/// quoted key's `\n` reaches it as a real newline. None may reach the output:
/// everything after the first line of an error would read as the program's
/// own words.
#[test]
fn a_syntax_error_is_one_line_whatever_the_keys_hold() {
    let k = FORGED_LINES;
    let sources = [
        (
            "duplicate in the root",
            format!("\"{k}\" = 1\n\"{k}\" = 2\n"),
        ),
        (
            "duplicate in a table",
            format!("[t]\n\"{k}\" = 1\n\"{k}\" = 2\n"),
        ),
        (
            "duplicate in a table with a hostile name",
            format!("[\"{k}\"]\na = 1\na = 2\n"),
        ),
        (
            "duplicate in an inline table",
            format!("x = {{ \"{k}\" = 1, \"{k}\" = 2 }}\n"),
        ),
        (
            "dotted key extending a value",
            format!("\"{k}\" = 1\n\"{k}\".b = 2\n"),
        ),
        ("table defined twice", format!("[\"{k}\"]\n[\"{k}\"]\n")),
        ("wrong type", format!("[package]\nname = [\"{k}\"]\n")),
        (
            "wrong type, string",
            format!("[components]\nexports = \"{k}\"\n"),
        ),
        ("not TOML", "[package\nname = 1\n".to_string()),
        (
            "control in the line",
            "a = \u{1b}[2J\r\u{202e}\n".to_string(),
        ),
    ];
    for (name, source) in sources {
        let error = parse(&source).expect_err(name);
        assert!(
            matches!(error, ManifestError::TomlSyntax(_)),
            "{name}: {error:?}"
        );
        for text in [error.to_string(), format!("{error:?}")] {
            assert!(
                !text.chars().any(|c| c.is_control() || c == '\u{202e}'),
                "{name}: {}",
                text.escape_debug()
            );
        }
    }
}

/// The line and column are still there, and the offending line is quoted.
#[test]
fn a_syntax_error_says_where() {
    let message = parse("[package]\nname = \"a\"\n  name    =    \"b\" # `x`\n")
        .unwrap_err()
        .to_string();
    assert!(
        message.starts_with("TOML syntax error: line 3, column 3: duplicate key"),
        "{message}"
    );
    // Runs of spaces are one space, quotes and backticks are escaped.
    assert!(
        message.ends_with("in the line ` name = \\\"b\\\" # \\u{60}x\\u{60}`"),
        "{message}"
    );
}

/// Spaces pad a line until a terminal wraps it, which forges a line without a
/// newline. Neither the reason nor the quoted line keeps a run of them, and
/// the quoted line is cut.
#[test]
fn a_syntax_error_cannot_be_padded() {
    let pad = " ".repeat(300);
    let tail = "y".repeat(500);
    let message = parse(&format!("\"a{pad}b\" = 1\n\"a{pad}b\" = 2 #{pad}{tail}\n"))
        .unwrap_err()
        .to_string();
    assert!(!message.contains("  "), "{message}");
    assert!(!message.contains(&"y".repeat(121)), "{message}");
}
