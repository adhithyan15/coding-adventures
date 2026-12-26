//! No build-time way to bring a bug back.
//!
//! The queue holds switches for deliberate defects (`Switches`), and one
//! source that salvages without being asked, so that the unit tests can show
//! they would notice each. A dependent must not be able to turn one on: they
//! exist under `cfg(test)` only, which no feature reaches.
//!
//! Two layers. A text allow-list: every line of the production sources that
//! mentions `cfg`, with the line it guards, and a manifest without features.
//! And what the compiler reads: the library is built and its dependency file
//! must name exactly the production sources and no environment variable.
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

fn conditions(text: &str) -> Vec<(&str, &str)> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.contains("cfg") && !l.starts_with("//"))
        .map(|(at, l)| (*l, lines.get(at + 1).copied().unwrap_or("")))
        .collect()
}

#[test]
fn the_sources_hold_only_the_listed_conditions() {
    for (name, allowed) in SOURCES {
        let text = read(&format!("src/{name}"));
        assert_eq!(conditions(&text), allowed, "{name}");
    }
    // The control: one more condition is seen.
    let more = read("src/state.rs") + "#[cfg(feature = \"mutants\")]\nfn skip() {}\n";
    assert_ne!(conditions(&more), SOURCES[6].1);
}

#[test]
fn the_manifest_offers_no_feature() {
    let manifest = read("Cargo.toml");
    assert!(!manifest.contains("features]") && !manifest.contains("optional"));
    assert!(!root().join("build.rs").exists(), "no build script");
}

#[test]
fn the_library_is_built_from_its_production_sources_only() {
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join("dep-info");
    fs::create_dir_all(&scratch).expect("a scratch directory");
    let deps = scratch.join("lib.d");
    let built = Command::new(env!("CARGO"))
        .args(["rustc", "--lib", "--quiet", "--offline", "--locked"])
        .arg("--manifest-path")
        .arg(root().join("Cargo.toml"))
        .arg("--target-dir")
        .arg(scratch.join("target"))
        .arg("--")
        .arg(format!("--emit=dep-info={}", deps.display()))
        .output()
        .expect("cargo runs");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let text = fs::read_to_string(&deps).expect("a dependency file");
    assert!(
        !text.contains("env-dep:"),
        "an environment variable is read"
    );
    // Paths are relative to the workspace, where the compiler runs.
    let workspace = root().parent().expect("the workspace");
    let mut found: Vec<PathBuf> = text
        .lines()
        .filter_map(|l| l.strip_suffix(':'))
        .map(|l| {
            workspace
                .join(l.replace("\\ ", " "))
                .canonicalize()
                .expect("a file that was read")
        })
        .collect();
    found.sort();
    let here = root().canonicalize().expect("the package");
    let expected: Vec<PathBuf> = SOURCES
        .iter()
        .map(|(name, _)| here.join("src").join(name))
        .collect();
    assert_eq!(found, expected);
}
