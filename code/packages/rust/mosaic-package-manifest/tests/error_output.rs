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
