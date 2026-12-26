//! No build-time way to bring a bug back.
//!
//! The ledger holds switches for deliberate defects (`Switches`, and the
//! salvaging source), so that the unit tests can show they would notice each
//! one. A release build must not let anyone who depends on the crate turn one
//! on: they exist under `cfg(test)` only, which neither a feature nor a
//! dependent's build can reach.
//!
//! What is checked, as an allow-list (anything not listed fails):
//!
//! * every line of `src/` that mentions `cfg`, together with the line it
//!   guards;
//! * no other way to vary or import code at build time (`env!`, `include!`,
//!   `#[path]`, block comments that could hide any of these, a build script);
//! * `Cargo.toml`: no features at all, exactly the three dependencies (an
//!   optional one would be a feature) and no table that could point the build
//!   elsewhere.
//!
//! The text scan is a cheap first layer, and words can be spelled past it
//! (`#[r#path = ..]`, a renamed `include!`). The structural layer under it
//! builds the library and reads the compiler's dependency file: the files read
//! into it must be exactly the seven production sources. No environment
//! variable may be read. That holds however a file was named.
//!
//! What is **not** checked: the dependency file describes the one build made
//! here (the host target, the dev profile), so code gated on another target or
//! profile is left to the `cfg` allow-list; and a flag held in an ordinary
//! field and tested with an ordinary `if` looks like real behaviour to both,
//! so review and the properties stand against it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The whole of `src/`, each file with its permitted conditional lines and the
/// line after each. A new file, or a new or moved `cfg`, fails until it is
/// listed here.
type Allowed = &'static [(&'static str, &'static str)];

const SOURCES: [(&str, Allowed); 13] = [
    ("capabilities.rs", &[]),
    // Test code: compiled under `cfg(test)` only.
    (
        "fuzz_tests.rs",
        &[(
            "const SCALE: usize = if cfg!(debug_assertions) { 10 } else { 1 };",
            "",
        )],
    ),
    // Test code: compiled under `cfg(test)` only.
    ("harness.rs", &[("#![cfg(test)]", "#![allow(dead_code)]")]),
    (
        "ledger.rs",
        &[
            ("#[cfg(test)]", "use crate::state::Switches;"),
            ("#[cfg(test)]", "impl<M: LogMedium> Ledger<Log<M>> {"),
        ],
    ),
    (
        "lib.rs",
        &[
            ("#[cfg(test)]", "extern crate self as effect_ledger;"),
            ("#[cfg(test)]", "mod fuzz_tests;"),
            ("#[cfg(test)]", "mod harness;"),
            ("#[cfg(test)]", "mod property_tests;"),
            ("#[cfg(test)]", "mod replay_tests;"),
            ("#[cfg(test)]", "mod resolvable_tests;"),
            ("#[cfg(test)]", "mod salvaging;"),
            (
                "#[cfg(doctest)]",
                r#"#[doc = include_str!("../README.md")]"#,
            ),
        ],
    ),
    // Test code: compiled under `cfg(test)` only.
    ("property_tests.rs", &[]),
    ("record.rs", &[]),
    // Test code: compiled under `cfg(test)` only.
    ("replay_tests.rs", &[("#![cfg(test)]", "")]),
    // Test code: compiled under `cfg(test)` only.
    ("resolvable_tests.rs", &[("#![cfg(test)]", "")]),
    // Test code: compiled under `cfg(test)` only.
    ("salvaging.rs", &[("#![cfg(test)]", "")]),
    ("space.rs", &[]),
    (
        "state.rs",
        &[
            (
                "#[cfg(test)]",
                "#[derive(Clone, Copy, PartialEq, Eq, Debug)]",
            ),
            ("#[cfg(test)]", "impl Switches {"),
            ("#[cfg(test)]", "let on = $state.switches.$name;"),
            ("#[cfg(not(test))]", "let on = false;"),
            ("#[cfg(test)]", "pub switches: Switches,"),
            ("#[cfg(test)]", "switches: Switches::SOUND,"),
        ],
    ),
    ("types.rs", &[]),
];

/// Why a source file is refused, or `Ok`.
fn check_source(text: &str, allowed: Allowed) -> Result<(), String> {
    // Rust allows space, line breaks and comments inside `#[ path` and before
    // a macro's `!`. So the words are looked for with all space removed, both
    // in the text as it is and with each line cut at `//`.
    let squeeze = |text: &str| -> String { text.chars().filter(|c| !c.is_whitespace()).collect() };
    let uncommented: String = text
        .lines()
        .map(|line| squeeze(line.split("//").next().unwrap_or("")))
        .collect();
    for word in ["/*", "*/"] {
        if text.contains(word) {
            return Err(format!("forbidden: {word}"));
        }
    }
    for word in ["env!", "include!", "include_bytes!", "#[path", "#![path"] {
        if squeeze(text).contains(word) || uncommented.contains(word) {
            return Err(format!("forbidden: {word}"));
        }
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let line = line.trim();
        // A line starting `//` with a quote may be the end of a string
        // literal with code after it, so only a quote-free one is a comment.
        let comment = line.starts_with("//") && !line.contains('"');
        if !comment && line.contains("cfg") {
            let next = lines.get(at + 1).map_or("", |l| l.trim());
            found.push((line, next));
        }
    }
    if found != allowed {
        return Err(format!("conditional lines differ: {found:?}"));
    }
    Ok(())
}

/// Library code may not act differently with debug assertions on: a
/// `debug_assert!` with a side effect, or a branch on
/// `cfg!(debug_assertions)`, is a hook that the unit tests always run with and
/// a release build does not. The words are refused outright, comments and all.
fn check_profile_independent(text: &str) -> Result<(), String> {
    let squeezed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    match squeezed.contains("debug_assert") {
        true => Err("depends on debug assertions".into()),
        false => Ok(()),
    }
}

/// Reads the manifest as the small subset of TOML it is allowed to be: table
/// headers and one-line `key = value` entries. Anything else is refused, so a
/// form this does not understand cannot slip past it.
fn check_manifest(text: &str) -> Result<(), String> {
    let mut table = "";
    let mut dependencies = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            table = line;
            if !["[package]", "[dependencies]", "[dev-dependencies]"].contains(&table) {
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
            "[dependencies]" => dependencies.push((key, value)),
            "[dev-dependencies]" => {}
            _ => return Err(format!("unexpected entry in {table:?}: {line}")),
        }
    }
    let expected = [
        ("record-log", r#"{ path = "../record-log" }"#),
        ("idempotency-store", r#"{ path = "../idempotency-store" }"#),
        ("mono-clock", r#"{ path = "../mono-clock" }"#),
    ];
    if dependencies != expected {
        return Err(format!("dependencies differ: {dependencies:?}"));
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
fn the_manifest_offers_no_feature() {
    assert_eq!(check_manifest(&read("Cargo.toml")), Ok(()));
    assert!(!root().join("build.rs").exists(), "no build script");
}

/// Builds the library of the package at `root` and returns why what the
/// compiler read is refused, or `Ok`. Paths in a dependency file are relative
/// to `workspace`, where the compiler runs.
fn check_dep_info(
    root: &Path,
    workspace: &Path,
    scratch: &Path,
    locked: &[&str],
    expected: &[&str],
) -> Result<(), String> {
    fs::create_dir_all(scratch).expect("a scratch directory");
    let deps = scratch.join("lib.d");
    // Cargo leaves an up-to-date build alone, and then this file with it.
    let built = Command::new(env!("CARGO"))
        .args(["rustc", "--lib", "--quiet", "--offline"])
        .args(locked)
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(scratch.join("target"))
        .arg("--")
        .arg(format!("--emit=dep-info={}", deps.display()))
        .output()
        .expect("cargo runs");
    if !built.status.success() {
        return Err(format!(
            "did not build: {}",
            String::from_utf8_lossy(&built.stderr)
        ));
    }
    let text = fs::read_to_string(&deps).map_err(|e| format!("no dependency file: {e}"))?;
    if text.contains("env-dep:") {
        return Err("an environment variable is read".into());
    }
    // Each file read has a line of its own, `path:`.
    let root = root.canonicalize().expect("the package");
    let mut read: Vec<PathBuf> = Vec::new();
    for line in text.lines().filter_map(|l| l.strip_suffix(':')) {
        let path = workspace.join(line.replace("\\ ", " "));
        let path = path.canonicalize().map_err(|e| format!("{line}: {e}"))?;
        read.push(path);
    }
    read.sort();
    let mut expected: Vec<PathBuf> = expected.iter().map(|f| root.join(f)).collect();
    expected.sort();
    if read != expected {
        return Err(format!("files read differ: {read:?}"));
    }
    // And what was read behaves the same with debug assertions on or off.
    for path in &read {
        let text = fs::read_to_string(path).map_err(|e| format!("{path:?}: {e}"))?;
        check_profile_independent(&text).map_err(|e| format!("{path:?}: {e}"))?;
    }
    Ok(())
}

#[test]
fn the_library_is_built_from_its_production_sources_only() {
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join("dep-info");
    let workspace = root().parent().expect("the workspace");
    let production = [
        "src/capabilities.rs",
        "src/ledger.rs",
        "src/lib.rs",
        "src/record.rs",
        "src/space.rs",
        "src/state.rs",
        "src/types.rs",
    ];
    let verdict = check_dep_info(root(), workspace, &scratch, &["--locked"], &production);
    assert_eq!(verdict, Ok(()));
}

/// Negative control for the dependency file: spellings the text scan is not
/// written for, each bringing in a file that is not listed.
#[test]
fn the_dependency_file_shows_what_the_text_scan_cannot() {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("dep-info-control");
    for (name, lib, ok) in [
        ("clean", "mod capabilities;\n", true),
        (
            "raw-path",
            "mod capabilities;\n#[r#path = \"../bug.rs\"]\nmod bug;\n",
            false,
        ),
        (
            "renamed-include",
            "mod capabilities;\nuse core::include as pull;\npull!(\"../bug.rs\");\n",
            false,
        ),
        (
            "environment",
            "mod capabilities;\nuse core::option_env as peek;\npub const S: Option<&str> = peek!(\"SKIP\");\n",
            false,
        ),
        (
            "debug-assert",
            "mod capabilities;\npub fn f(n: &mut u8) {\n    debug_assert!({ *n += 1; true });\n}\n",
            false,
        ),
        (
            "debug-assertions",
            "mod capabilities;\npub const fn f() -> bool {\n    cfg!(debug_assertions)\n}\n",
            false,
        ),
    ] {
        let package = base.join(name);
        fs::create_dir_all(package.join("src")).expect("a scratch package");
        let manifest = "[package]\nname = \"control\"\nversion = \"0.0.0\"\n\
                        edition = \"2021\"\n[workspace]\n";
        for (file, text) in [
            ("Cargo.toml", manifest),
            ("src/lib.rs", lib),
            ("src/capabilities.rs", ""),
            ("bug.rs", ""),
        ] {
            fs::write(package.join(file), text).expect("writable");
        }
        let out = base.join(name).join("out");
        let two = ["src/capabilities.rs", "src/lib.rs"];
        let verdict = check_dep_info(&package, &package, &out, &[], &two);
        assert_eq!(verdict.is_ok(), ok, "{name}: {verdict:?}");
        assert!(
            !verdict.is_err_and(|e| e.starts_with("did not build")),
            "{name} must build to be a control"
        );
    }
}

/// Negative control: the gate has to be able to fail. Each of these is a way a
/// bug could be brought back, and each must be refused.
#[test]
fn the_gate_rejects_what_it_is_there_to_reject() {
    let allowed: Allowed = &[("#[cfg(test)]", "mod sweep;")];
    let good = "fn f() {}\n#[cfg(test)]\nmod sweep;\n";
    assert_eq!(check_source(good, allowed), Ok(()));
    for bad in [
        "#[cfg(feature = \"mutants\")]\nflaw: Option<Flaw>,\n",
        "if cfg!(debug_assertions) {}\n",
        "#[cfg_attr(feature = \"x\", path = \"y.rs\")]\nmod m;\n",
        "#![cfg(unix)]\n",
        "const S: Option<&str> = option_env!(\"SKIP\");\n",
        "include!(\"../bug.rs\");\n",
        "/*\n// */ #[cfg(unix)]\n",
        "#[ path = \"bug.rs\"]\nmod m;\n",
        "#[ // why\npath = \"bug.rs\"]\nmod m;\n",
        "# [\npath = \"bug.rs\"]\nmod m;\n",
        "#! [path = \"bug.rs\"]\n",
        "const S: &str = env !(\"SKIP\");\n",
        "include\n!(\"../bug.rs\");\n",
        "const S: &str = \"\n// \"; #[cfg(unix)]\nfn bug() {}\n",
    ] {
        let text = format!("{good}{bad}");
        assert!(check_source(&text, allowed).is_err(), "accepted: {bad}");
    }
    // A listed line that now guards something else, or nothing that does.
    assert!(check_source("#[cfg(test)]\nfn skip() {}\n", allowed).is_err());
    assert!(check_source("mod sweep;\n", allowed).is_err());

    for bad in [
        "debug_assert!({ self.n += 1; true });",
        "debug_assert_eq!(take(), 1);",
        "if cfg!(debug_assertions) {}",
        "use core::debug_assert as check;",
    ] {
        assert!(check_profile_independent(bad).is_err(), "accepted: {bad}");
    }
    assert_eq!(check_profile_independent("assert!(x);"), Ok(()));

    let manifest = read("Cargo.toml");
    for (from, to) in [
        ("[dependencies]", "[features]\nmutants = []\n[dependencies]"),
        (
            "[dependencies]",
            "[dependencies]\nx = { path = \"x\", optional = true }",
        ),
        (
            "[dependencies]",
            "[lib]\npath = \"other.rs\"\n[dependencies]",
        ),
        ("license", "build = \"b.rs\"\nlicense"),
        ("[package]", "features.mutants = []\n[package]"),
        (
            "{ path = \"../record-log\" }",
            "{ path = \"../record-log\", features = [\"fake\"] }",
        ),
        ("../mono-clock", "../other-clock"),
    ] {
        let text = manifest.replacen(from, to, 1);
        assert_ne!(text, manifest, "the control did not apply: {from}");
        assert!(check_manifest(&text).is_err(), "accepted: {to}");
    }
}
