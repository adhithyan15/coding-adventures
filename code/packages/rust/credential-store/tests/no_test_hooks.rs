//! No build of the library can switch a defect on.
//!
//! The store holds mutants (deliberate defects) so that the unit tests can
//! show they would notice each. A dependent must not be able to turn one on:
//! they exist under `cfg(test)` only, which no feature reaches.
//!
//! Two layers, as in `durable-queue`, whose comment reader is reused here. A
//! text allow-list over the sources with comments removed: every line that
//! mentions `cfg` with the line it guards, the whole of `mutant!`, no other way
//! to bring code in, and only the two listed features. And what the compiler
//! reads: the library is built and its dependency file must name exactly the
//! production sources and no environment variable, for each feature set.
//! Neither sees a defect held in an ordinary field and tested with an ordinary
//! `if`; review and the properties stand against that.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The production sources, each with its conditional lines and what each guards.
const SOURCES: [(&str, &[(&str, &str)]); 13] = [
    ("attempts.rs", &[]),
    ("capabilities.rs", &[]),
    ("conformance.rs", &[]),
    ("counter.rs", &[]),
    ("fake.rs", &[]),
    ("flash.rs", &[]),
    ("layout.rs", &[]),
    (
        "lib.rs",
        &[
            (
                "#[cfg(any(test, feature = \"fake\"))]",
                "extern crate alloc;",
            ),
            ("#[cfg(test)]", "extern crate std;"),
            ("#[cfg(feature = \"fake\")]", "pub mod conformance;"),
            ("#[cfg(feature = \"fake\")]", "pub mod fake;"),
            ("#[cfg(feature = \"provisioning\")]", "pub mod provision;"),
            ("#[cfg(test)]", "extern crate self as credential_store;"),
            ("#[cfg(test)]", "mod tests;"),
            (
                "#[cfg(all(doctest, feature = \"fake\"))]",
                "#[doc = include_str!(\"../README.md\")]",
            ),
        ],
    ),
    (
        "mutant.rs",
        &[
            ("#[cfg(test)]", "let on = {"),
            ("#[cfg(not(test))]", "let on = false;"),
            (
                "#[cfg(test)]",
                "#[derive(Clone, Copy, PartialEq, Eq, Debug)]",
            ),
        ],
    ),
    ("provision.rs", &[]),
    (
        "replay.rs",
        &[(
            "#[cfg(any(test, feature = \"provisioning\"))]",
            "pub(crate) fn empty_record() -> [u8; HEAD] {",
        )],
    ),
    (
        "store.rs",
        &[
            ("#[cfg(test)]", "pub(crate) mutants: u64,"),
            ("#[cfg(test)]", "mutants: 0,"),
            (
                "#[cfg(test)]",
                "pub(crate) fn flash_mut(&mut self) -> &mut F {",
            ),
            (
                "#[cfg(test)]",
                "pub(crate) fn probe(&mut self, i: u8, wait: Wait) -> alloc::vec::Vec<u8> {",
            ),
        ],
    ),
    ("wipe.rs", &[]),
];

/// The feature sets and the sources each build must read, and no others.
const BUILDS: [(&[&str], &[&str]); 3] = [
    (
        &[],
        &[
            "attempts.rs",
            "capabilities.rs",
            "counter.rs",
            "flash.rs",
            "layout.rs",
            "lib.rs",
            "mutant.rs",
            "replay.rs",
            "store.rs",
            "wipe.rs",
        ],
    ),
    (
        &["provisioning"],
        &[
            "attempts.rs",
            "capabilities.rs",
            "counter.rs",
            "flash.rs",
            "layout.rs",
            "lib.rs",
            "mutant.rs",
            "provision.rs",
            "replay.rs",
            "store.rs",
            "wipe.rs",
        ],
    ),
    (
        &["fake"],
        &[
            "attempts.rs",
            "capabilities.rs",
            "conformance.rs",
            "counter.rs",
            "fake.rs",
            "flash.rs",
            "layout.rs",
            "lib.rs",
            "mutant.rs",
            "replay.rs",
            "store.rs",
            "wipe.rs",
        ],
    ),
];

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &str) -> String {
    fs::read_to_string(root().join(path)).expect("readable")
}

/// The source with every comment replaced by nothing, newlines kept. Strings
/// and character literals are copied whole, so `"//"` is not a comment and a
/// quote inside a comment opens no string.
fn uncommented(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '/' && at(i + 1) == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && at(i + 1) == '*' {
            // Block comments nest.
            let mut depth = 0;
            while i < chars.len() {
                if at(i) == '/' && at(i + 1) == '*' {
                    depth += 1;
                    i += 2;
                } else if at(i) == '*' && at(i + 1) == '/' {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if at(i) == '\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
            }
            out.push(' ');
            continue;
        }
        let start = i;
        // A raw string: `r`, `br` or `cr`, some `#`, a quote; no escapes.
        let prefixed = i > 0 && word(at(i - 1)) && !matches!(at(i - 1), 'b' | 'c');
        let hashes = chars[i + 1..].iter().take_while(|&&h| h == '#').count();
        if c == 'r' && !prefixed && at(i + 1 + hashes) == '"' {
            i += hashes + 2;
            while i < chars.len() && !(at(i) == '"' && (1..=hashes).all(|n| at(i + n) == '#')) {
                i += 1;
            }
            i += hashes + 1;
        } else if c == '"' || (c == '\'' && (at(i + 1) == '\\' || at(i + 2) == '\'')) {
            // A string, or a character literal (a lifetime has no close).
            i += 1;
            while i < chars.len() && chars[i] != c {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
        } else {
            i += 1;
        }
        out.extend(&chars[start..i.min(chars.len())]);
    }
    out
}

fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// `mutant!`, whole, without space: outside `cfg(test)` it is `false`.
const MUTANT: &str = "macro_rules!mutant{($set:expr,$name:ident)=>{{\
#[cfg(test)]leton={usecrate::mutant::Mutant::*;$set&(1u64<<($nameasu32))!=0};\
#[cfg(not(test))]leton=false;\
on}};}";

/// Why a source file is refused, or `Ok`.
fn check_source(name: &str, text: &str, allowed: &[(&str, &str)]) -> Result<(), String> {
    let code = uncommented(text);
    let squeezed = squeeze(&code);
    let readme = name == "lib.rs";
    for word in ["env!", "include!", "include_bytes!", "#[path", "#![path"] {
        if squeezed.contains(word) {
            return Err(format!("forbidden: {word}"));
        }
    }
    if !readme && squeezed.contains("include_str!") {
        return Err("forbidden: include_str!".into());
    }
    // The one macro of the crate, compared whole.
    let macros = squeezed.matches("macro_rules!").count();
    match name {
        "mutant.rs" if macros != 1 || !squeezed.contains(MUTANT) => {
            return Err("mutant! is not as listed".into())
        }
        "mutant.rs" => {}
        _ if macros != 0 => return Err("a macro that is not listed".into()),
        _ => {}
    }
    let lines: Vec<&str> = code.lines().map(str::trim).collect();
    let found: Vec<(&str, &str)> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.contains("cfg"))
        .map(|(at, l)| (*l, lines.get(at + 1).copied().unwrap_or("")))
        .collect();
    match found == allowed {
        true => Ok(()),
        false => Err(format!("conditional lines differ: {found:?}")),
    }
}

fn allowed(name: &str) -> &'static [(&'static str, &'static str)] {
    SOURCES.iter().find(|s| s.0 == name).expect("listed").1
}

/// Negative control: each of these brings a defect into a real build.
#[test]
fn the_gate_rejects_what_it_is_there_to_reject() {
    let text = read("src/mutant.rs");
    let listed = allowed("mutant.rs");
    assert_eq!(check_source("mutant.rs", &text, listed), Ok(()));
    for bad in [
        "/*\n// */ #[cfg(debug_assertions)]\nfn bug() {}\n",
        "const S: &str = \"/*\"; #[cfg(unix)]\nfn bug() {}\n",
        "#[cfg(feature = \"mutants\")]\nfn skip() {}\n",
        "if cfg!(debug_assertions) {}\n",
        "include /* why */ !(\"../bug.rs\");\n",
        "const S: Option<&str> = option_env!(\"SKIP\");\n",
        "macro_rules! mutant { ($s:expr, $n:ident) => { true }; }\n",
    ] {
        let changed = text.clone() + bad;
        assert!(
            check_source("mutant.rs", &changed, listed).is_err(),
            "{bad}"
        );
    }
    let flipped = text.replace("let on = false;", "let on = true;");
    assert_ne!(flipped, text);
    assert!(check_source("mutant.rs", &flipped, listed).is_err());
    let words = text.clone() + "// #[cfg(unix)] include!\n/* cfg! */\n";
    assert_eq!(check_source("mutant.rs", &words, listed), Ok(()));
}

#[test]
fn the_sources_hold_only_the_listed_conditions() {
    let mut on_disk: Vec<String> = fs::read_dir(root().join("src"))
        .expect("src")
        .map(|e| e.expect("entry").file_name().into_string().expect("utf-8"))
        .filter(|n| n.ends_with(".rs"))
        .collect();
    on_disk.sort();
    let listed: Vec<&str> = SOURCES.iter().map(|s| s.0).collect();
    assert_eq!(on_disk, listed, "a source file is not listed");
    for name in listed {
        let text = read(&format!("src/{name}"));
        assert_eq!(check_source(name, &text, allowed(name)), Ok(()), "{name}");
    }
}

#[test]
fn the_manifest_offers_only_the_two_features() {
    let manifest = read("Cargo.toml");
    let features = manifest
        .split("[features]")
        .nth(1)
        .and_then(|rest| rest.split("\n[").next())
        .expect("a features table");
    let names: Vec<&str> = features
        .lines()
        .filter(|l| !l.trim_start().starts_with('#') && l.contains('='))
        .collect();
    assert_eq!(names, ["default = []", "provisioning = []", "fake = []"]);
    assert!(!manifest.contains("optional"));
    assert!(!root().join("build.rs").exists(), "no build script");
}

/// Builds the library of the package at `root` and returns why what the
/// compiler read is refused, or `Ok`. Paths in a dependency file are relative
/// to `workspace`, where the compiler runs.
fn check_dep_info(
    root: &Path,
    workspace: &Path,
    scratch: &Path,
    sources: &[&str],
    extra: &[&str],
) -> Result<(), String> {
    fs::create_dir_all(scratch).expect("a scratch directory");
    let deps = scratch.join("lib.d");
    // A changed environment variable makes cargo rebuild and rewrite the file.
    let _ = fs::remove_file(&deps);
    let built = Command::new(env!("CARGO"))
        .args(["rustc", "--lib", "--quiet", "--offline"])
        .args(extra)
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(scratch.join("target"))
        .arg("--")
        .arg(format!("--emit=dep-info={}", deps.display()))
        .output()
        .expect("cargo runs");
    if !built.status.success() {
        let why = String::from_utf8_lossy(&built.stderr);
        return Err(format!("did not build: {why}"));
    }
    let text = fs::read_to_string(&deps).map_err(|e| format!("no dependency file: {e}"))?;
    if text.contains("env-dep:") {
        return Err("an environment variable is read".into());
    }
    let mut found = Vec::new();
    // Each file read has a line of its own, `path:`.
    for line in text.lines().filter_map(|l| l.strip_suffix(':')) {
        let path = workspace.join(line.replace("\\ ", " "));
        found.push(path.canonicalize().map_err(|e| format!("{line}: {e}"))?);
    }
    found.sort();
    let here = root.canonicalize().expect("the package");
    let expected: Vec<PathBuf> = sources.iter().map(|f| here.join("src").join(f)).collect();
    match found == expected {
        true => Ok(()),
        false => Err(format!("files read differ: {found:?}")),
    }
}

#[test]
fn the_library_is_built_from_its_production_sources_only() {
    let workspace = root().parent().expect("the workspace");
    for (features, sources) in BUILDS {
        let tag = format!("dep-info-{}", features.join("-"));
        let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join(tag);
        let joined = features.join(",");
        let mut extra = vec!["--locked"];
        if !features.is_empty() {
            extra.extend(["--features", &joined]);
        }
        let verdict = check_dep_info(root(), workspace, &scratch, sources, &extra);
        assert_eq!(verdict, Ok(()), "{features:?}");
    }
}

/// Negative control for the dependency file: spellings the text scan is not
/// written for, each bringing in something that is not a listed source.
#[test]
fn the_dependency_file_shows_what_the_text_scan_cannot() {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("dep-info-control");
    for (name, lib, ok) in [
        ("clean", "", true),
        ("raw-path", "#[r#path = \"../bug.rs\"]\nmod bug;\n", false),
        (
            "renamed-include",
            "use core::include as pull;\npull!(\"../bug.rs\");\n",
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
            ("bug.rs", ""),
        ] {
            fs::write(package.join(file), text).expect("writable");
        }
        let scratch = package.join("out");
        let verdict = check_dep_info(&package, &package, &scratch, &["lib.rs"], &[]);
        assert_eq!(verdict.is_ok(), ok, "{name}: {verdict:?}");
        let built = !verdict.is_err_and(|e| e.starts_with("did not build"));
        assert!(built, "{name} must build to be a control");
    }
}
