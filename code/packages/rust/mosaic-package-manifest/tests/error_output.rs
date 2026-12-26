//! # What an error prints is safe, whatever the author wrote
//!
//! Errors carry what was written in the manifest, and both `Display` and
//! `Debug` end up in terminals and logs. A dependency's manifest is written by
//! someone else, so neither may be unbounded, carry characters that change how
//! a line is read, or let a value pose as part of the message.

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
