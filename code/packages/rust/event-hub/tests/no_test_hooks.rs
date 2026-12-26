//! No build-time way to bring a bug back.
//!
//! A *mutant* is a copy of a bug, kept to show that a test would catch it. It
//! belongs to the tests. A release build must not hold one that someone who
//! depends on the crate can turn on.
//!
//! What is checked, as an allow-list (anything not listed fails):
//!
//! * every line of `src/` that mentions `cfg`, together with the line it
//!   guards;
//! * no other way to vary or import code at build time (`env!`, `include!`,
//!   `#[path]`, block comments that could hide any of these, a build script);
//! * the unit-test module is the last item of its file;
//! * `Cargo.toml`: the features are exactly `default` and `fake`, there are no
//!   dependencies (an optional one is a feature too) and no table that could
//!   point the build elsewhere.
//!
//! What is **not** checked: a flag held in an ordinary field and tested with an
//! ordinary `if`. No scan of the text can tell that from real behaviour; review
//! and the properties are what stand against it.

use std::fs;
use std::path::Path;

/// The whole of `src/`, each file with its permitted conditional lines and the
/// line after each. A new file, or a new or moved `cfg`, fails until it is
/// listed here.
type Allowed = &'static [(&'static str, &'static str)];

const SOURCES: [(&str, Allowed); 6] = [
    ("capabilities.rs", &[]),
    ("fake.rs", &[]),
    ("hub.rs", &[("#[cfg(test)]", "mod tests {")]),
    (
        "lib.rs",
        &[
            (r#"#[cfg(feature = "fake")]"#, "mod fake;"),
            (
                r#"#[cfg(feature = "fake")]"#,
                "pub use fake::{FaultySeqSource, SeqFault};",
            ),
            (
                "#[cfg(doctest)]",
                r#"#[doc = include_str!("../README.md")]"#,
            ),
        ],
    ),
    ("retained.rs", &[]),
    ("seq.rs", &[]),
];

/// Why a source file is refused, or `Ok`.
fn check_source(text: &str, allowed: Allowed) -> Result<(), String> {
    for word in ["/*", "*/", "env!", "include!", "include_bytes!", "#[path"] {
        if text.contains(word) {
            return Err(format!("forbidden: {word}"));
        }
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let line = line.trim();
        if !line.starts_with("//") && line.contains("cfg") {
            let next = lines.get(at + 1).map_or("", |l| l.trim());
            found.push((line, next));
        }
    }
    if found != allowed {
        return Err(format!("conditional lines differ: {found:?}"));
    }
    // After `#[cfg(test)] mod tests {` everything is indented until the brace
    // that closes the module, and that brace ends the file. (BUILD runs
    // `cargo fmt --check`, so indentation can be relied on.)
    if let Some(start) = lines.iter().position(|l| *l == "#[cfg(test)]") {
        let body = &lines[start + 2..];
        let close = body
            .iter()
            .position(|l| !l.is_empty() && !l.starts_with(' '));
        if close.is_none_or(|c| body[c] != "}" || c + 1 != body.len()) {
            return Err("the unit-test module is not the last item".into());
        }
    }
    Ok(())
}

/// Reads the manifest as the small subset of TOML it is allowed to be: table
/// headers and one-line `key = value` entries. Anything else is refused, so a
/// form this does not understand cannot slip past it.
fn check_manifest(text: &str) -> Result<(), String> {
    let mut table = "";
    let mut features = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            table = line;
            if ![
                "[package]",
                "[features]",
                "[dependencies]",
                "[dev-dependencies]",
            ]
            .contains(&table)
            {
                return Err(format!("unexpected table {table}"));
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("unreadable line {line}"));
        };
        let (key, value) = (key.trim(), value.trim());
        match table {
            "[package]"
                if ["name", "version", "edition", "description", "license"].contains(&key) => {}
            "[features]" => features.push((key, value)),
            "[dev-dependencies]" => {}
            _ => return Err(format!("unexpected entry in {table:?}: {line}")),
        }
    }
    if features != [("default", "[]"), ("fake", "[]")] {
        return Err(format!("features differ: {features:?}"));
    }
    Ok(())
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &str) -> String {
    fs::read_to_string(root().join(path)).expect("readable")
}

#[test]
fn the_sources_hold_only_the_listed_conditions() {
    let mut found: Vec<String> = fs::read_dir(root().join("src"))
        .expect("src is readable")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    found.sort();
    assert_eq!(found, SOURCES.map(|(name, _)| name));
    for (name, allowed) in SOURCES {
        let verdict = check_source(&read(&format!("src/{name}")), allowed);
        assert_eq!(verdict, Ok(()), "{name}");
    }
}

#[test]
fn the_manifest_offers_only_the_fake() {
    assert_eq!(check_manifest(&read("Cargo.toml")), Ok(()));
    assert!(!root().join("build.rs").exists(), "no build script");
}

/// Negative control: the gate has to be able to fail. Each of these is a way a
/// bug could be brought back, and each must be refused.
#[test]
fn the_gate_rejects_what_it_is_there_to_reject() {
    let hub: Allowed = SOURCES[2].1;
    let good = "fn f() {}\n#[cfg(test)]\nmod tests {\n    fn t() {}\n}\n";
    assert_eq!(check_source(good, hub), Ok(()));
    for bad in [
        "#[cfg(feature = \"drop_gap\")]\n{ self.missed = 0; }\n",
        "if cfg!(debug_assertions) {}\n",
        "#[cfg_attr(feature = \"x\", path = \"y.rs\")]\nmod m;\n",
        "#![cfg(unix)]\n",
        "const S: Option<&str> = option_env!(\"SKIP\");\n",
        "include!(\"../bug.rs\");\n",
        "/*\n// */ #[cfg(unix)]\n",
        "fn after_the_tests() {}\n",
    ] {
        let text = format!("{good}{bad}");
        assert!(check_source(&text, hub).is_err(), "accepted: {bad}");
    }
    // A listed line that now guards something else.
    let moved = "#[cfg(test)]\nfn skip() {}\n";
    assert!(check_source(moved, hub).is_err());

    let manifest = read("Cargo.toml");
    for (from, to) in [
        ("fake = []", "fake = []\ndrop_gap = []"),
        ("default = []", "default = [\"fake\"]"),
        (
            "[dependencies]",
            "[dependencies]\nx = { path = \"x\", optional = true }",
        ),
        (
            "[dependencies]",
            "[lib]\npath = \"other.rs\"\n[dependencies]",
        ),
        ("license", "build = \"b.rs\"\nlicense"),
        ("[package]", "features.drop_gap = []\n[package]"),
    ] {
        let text = manifest.replacen(from, to, 1);
        assert_ne!(text, manifest, "the control did not apply: {from}");
        assert!(check_manifest(&text).is_err(), "accepted: {to}");
    }
}
