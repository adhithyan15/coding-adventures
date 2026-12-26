//! No build-time way to bring a bug back.
//!
//! The queue holds switches for deliberate defects (`Switches`), and one
//! source that salvages without being asked, so that the unit tests can show
//! they would notice each. A dependent must not be able to turn one on: they
//! exist under `cfg(test)` only, which no feature reaches.
//!
//! Two layers. A text allow-list over the sources with comments removed (by a
//! reader that knows strings from comments): every line that mentions `cfg`
//! with the line it guards, the whole body of `flawed!`, no other way to bring
//! code in, and a manifest without features. And what the compiler reads: the
//! library is built and its dependency file must name exactly the production
//! sources and no environment variable.
//! Neither sees a defect held in an ordinary field and tested with an ordinary
//! `if`; review and the properties stand against that.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The production sources, each with its conditional lines and what each guards.
const SOURCES: [(&str, &[(&str, &str)]); 8] = [
    ("capabilities.rs", &[]),
    ("fence.rs", &[("#[cfg(test)]", "mod tests {")]),
    (
        "lib.rs",
        &[
            ("#[cfg(doctest)]", "#[doc = include_str!(\"../README.md\")]"),
            ("#[cfg(test)]", "mod fuzz_tests;"),
            ("#[cfg(test)]", "mod harness;"),
            ("#[cfg(test)]", "mod lease_tests;"),
            ("#[cfg(test)]", "mod property_tests;"),
            ("#[cfg(test)]", "mod replay_tests;"),
            ("#[cfg(test)]", "mod tests;"),
            ("#[cfg(test)]", "extern crate self as durable_queue;"),
        ],
    ),
    (
        "queue.rs",
        &[
            ("#[cfg(test)]", "if switches.salvage {"),
            ("#[cfg(test)]", "struct Salvaging<M: LogMedium> {"),
            (
                "#[cfg(test)]",
                "impl<M: LogMedium> RecordSource for Salvaging<M> {",
            ),
        ],
    ),
    ("record.rs", &[]),
    ("space.rs", &[("#[cfg(test)]", "mod tests {")]),
    (
        "state.rs",
        &[
            (
                "#[cfg(test)]",
                "#[derive(Clone, Copy, PartialEq, Eq, Debug)]",
            ),
            ("#[cfg(test)]", "impl Switches {"),
            (
                "#[cfg(not(test))]",
                "#[derive(Clone, Copy, PartialEq, Eq, Debug)]",
            ),
            ("#[cfg(not(test))]", "impl Switches {"),
            ("#[cfg(test)]", "let on = $switches.$name;"),
            ("#[cfg(not(test))]", "let on = {"),
        ],
    ),
    ("types.rs", &[]),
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

/// `flawed!`, whole, without space: outside `cfg(test)` it is `false`.
const FLAWED: &str = "macro_rules!flawed{($switches:expr,$name:ident)=>{{\
#[cfg(test)]leton=$switches.$name;\
#[cfg(not(test))]leton={let_:crate::state::Switches=$switches;false};\
on}};}";

/// Why a source file is refused, or `Ok`.
fn check_source(name: &str, text: &str, allowed: &[(&str, &str)]) -> Result<(), String> {
    let code = uncommented(text);
    let squeezed = squeeze(&code);
    for word in ["env!", "include!", "include_bytes!", "#[path", "#![path"] {
        if squeezed.contains(word) {
            return Err(format!("forbidden: {word}"));
        }
    }
    // The one macro of the crate, compared whole.
    let macros = squeezed.matches("macro_rules!").count();
    match name {
        "state.rs" if macros != 1 || !squeezed.contains(FLAWED) => {
            return Err("flawed! is not as listed".into())
        }
        "state.rs" => {}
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

/// Negative control: each of these brings a defect into a real build.
#[test]
fn the_gate_rejects_what_it_is_there_to_reject() {
    let state = read("src/state.rs");
    let allowed = SOURCES[6].1;
    assert_eq!(check_source("state.rs", &state, allowed), Ok(()));
    for bad in [
        "/*\n// */ #[cfg(debug_assertions)]\nfn bug() {}\n",
        "/* /* */\n// */ #[cfg(unix)]\n",
        "const S: &str = \"/*\"; #[cfg(unix)]\nfn bug() {}\n",
        "const S: &str = r#\"\"/*\"#; #[cfg(unix)]\n",
        "const C: char = '\"'; #[cfg(unix)]\n",
        "#[cfg(feature = \"mutants\")]\nfn skip() {}\n",
        "if cfg!(debug_assertions) {}\n",
        "include /* why */ !(\"../bug.rs\");\n",
        "#[ // why\npath = \"bug.rs\"]\nmod m;\n",
        "const S: Option<&str> = option_env!(\"SKIP\");\n",
        "macro_rules! flawed { ($s:expr, $n:ident) => { true }; }\n",
    ] {
        let text = state.clone() + bad;
        assert!(check_source("state.rs", &text, allowed).is_err(), "{bad}");
    }
    let flipped = state.replace("false\n        };", "true\n        };");
    assert_ne!(flipped, state);
    assert!(check_source("state.rs", &flipped, allowed).is_err());
    // And what is only words passes: comments are not code.
    let words = state.clone() + "// #[cfg(unix)] include!\n/* cfg! /* env! */ */\n";
    assert_eq!(check_source("state.rs", &words, allowed), Ok(()));
}

#[test]
fn the_sources_hold_only_the_listed_conditions() {
    for (name, allowed) in SOURCES {
        let text = read(&format!("src/{name}"));
        assert_eq!(check_source(name, &text, allowed), Ok(()), "{name}");
    }
}

#[test]
fn the_manifest_offers_no_feature() {
    let manifest = read("Cargo.toml");
    assert!(!manifest.contains("features]") && !manifest.contains("optional"));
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
    locked: &[&str],
) -> Result<(), String> {
    fs::create_dir_all(scratch).expect("a scratch directory");
    let deps = scratch.join("lib.d");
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
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join("dep-info");
    let workspace = root().parent().expect("the workspace");
    let names = SOURCES.map(|(name, _)| name);
    let verdict = check_dep_info(root(), workspace, &scratch, &names, &["--locked"]);
    assert_eq!(verdict, Ok(()));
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
        (
            "environment",
            "use core::option_env as peek;\npub const S: Option<&str> = peek!(\"SKIP\");\n",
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
