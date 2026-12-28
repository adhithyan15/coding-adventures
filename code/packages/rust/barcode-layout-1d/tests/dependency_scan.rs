//! # The dependency scan
//!
//! `barcode-layout-1d` must build where there is no font stack, for instance
//! `wasm32-unknown-unknown`. One innocent line in a `Cargo.toml` could undo that,
//! here or in a crate this one depends on, so this test walks the *normal*
//! dependency closure and compares it with an allowlist.
//!
//! ```text
//! barcode-layout-1d
//!   +-- paint-instructions
//!   |     +-- pixel-container
//!   +-- text-interfaces            (traits only, no backend)
//! ```
//!
//! An allowlist, not a blocklist: `text-native` is caught, and so is any other
//! newcomer. Every dependency must be a `path` one, because a registry crate
//! would have a closure this test could not see.
//!
//! The scanner reads only the TOML shapes Cargo manifests use for dependencies.
//! `dev-dependencies` are left out on purpose: they never reach a consumer.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// One declared dependency: the real package name and, if local, its path.
#[derive(Debug, PartialEq)]
struct Dependency {
    name: String,
    path: Option<String>,
}

/// The text of `key = "value"` inside `line`, if present.
fn quoted_value(line: &str, key: &str) -> Option<String> {
    for (at, _) in line.match_indices(key) {
        let before = line[..at].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '_') {
            continue;
        }
        let rest = line[at + key.len()..].trim_start();
        if let Some(rest) = rest.strip_prefix('=') {
            let rest = rest.trim_start();
            let quote = rest.chars().next()?;
            if quote == '"' || quote == '\'' {
                return rest[1..].split(quote).next().map(str::to_string);
            }
        }
    }
    None
}

/// Is this `[header]` a normal or build dependency table? Returns the crate
/// name too for the long form, `[dependencies.name]`.
fn dependency_table(header: &str) -> Option<Option<String>> {
    // `[target.'cfg(...)'.dependencies]` ends the same way as `[dependencies]`.
    let parts: Vec<&str> = header.rsplitn(3, '.').collect();
    let is_table = |part: &str| part == "dependencies" || part == "build-dependencies";
    if is_table(parts[0]) {
        Some(None)
    } else if parts.len() > 1 && is_table(parts[1]) {
        Some(Some(parts[0].trim_matches(['"', '\'']).to_string()))
    } else {
        None
    }
}

/// List the normal and build dependencies a manifest declares.
///
/// `str::lines` strips `\r\n` as well as `\n`, so a Windows checkout with CRLF
/// line endings scans exactly like a Unix one.
fn dependencies(manifest: &str) -> Vec<Dependency> {
    let mut found: Vec<Dependency> = Vec::new();
    // `None`: not in a dependency table. `Some(false)`: in `name = ...` form.
    // `Some(true)`: in the body of `[dependencies.name]`.
    let mut table: Option<bool> = None;
    // Open brackets carried over from a multi-line `features = [ ... ]`.
    let mut depth = 0i32;

    for line in manifest.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if depth == 0 && line.starts_with('[') {
            let header = line.trim_matches(['[', ']']).trim();
            table = dependency_table(header).map(|long| match long {
                Some(name) => {
                    found.push(Dependency { name, path: None });
                    true
                }
                None => false,
            });
            continue;
        }
        let continuation = depth > 0;
        depth += line.matches(['[', '{']).count() as i32;
        depth -= line.matches([']', '}']).count() as i32;

        match table {
            Some(true) => {
                let last = found.last_mut().expect("table pushed an entry");
                if let Some(path) = quoted_value(line, "path") {
                    last.path = Some(path);
                }
                if let Some(package) = quoted_value(line, "package") {
                    last.name = package;
                }
            }
            Some(false) if !continuation => {
                if let Some((key, value)) = line.split_once('=') {
                    // `name.workspace = true` declares `name`.
                    let key = key.trim().split('.').next().unwrap_or("");
                    found.push(Dependency {
                        name: quoted_value(value, "package")
                            .unwrap_or_else(|| key.trim_matches(['"', '\'']).to_string()),
                        path: quoted_value(value, "path"),
                    });
                }
            }
            _ => {}
        }
    }
    found
}

/// Every crate reachable from the manifest in `root` through normal dependencies.
fn closure(root: &Path) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut pending: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let manifest = fs::read_to_string(directory.join("Cargo.toml"))
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", directory.display()));
        for dependency in dependencies(&manifest) {
            let path = dependency.path.unwrap_or_else(|| {
                panic!(
                    "{} is not a path dependency, so its closure cannot be scanned",
                    dependency.name
                )
            });
            if seen.insert(dependency.name) {
                // Join one component at a time so separators are native.
                let next = path
                    .split('/')
                    .fold(directory.clone(), |at, part| at.join(part));
                pending.push(next);
            }
        }
    }
    seen
}

#[test]
fn normal_dependency_closure_has_no_native_text_stack() {
    let found = closure(Path::new(env!("CARGO_MANIFEST_DIR")));
    let allowed: BTreeSet<String> = ["paint-instructions", "pixel-container", "text-interfaces"]
        .into_iter()
        .map(str::to_string)
        .collect();
    assert_eq!(found, allowed);
}

/// Negative control: the scanner must see `text-native` however it is spelled,
/// or the test above would pass for the wrong reason.
#[test]
fn scanner_catches_text_native_in_every_spelling() {
    let spellings = [
        "[dependencies]\ntext-native = { path = \"../text-native\" }\n",
        "[dependencies]\r\ntext-native = { path = \"../text-native\" }\r\n",
        "[dependencies]\ntext-native.workspace = true\n",
        "[dependencies]\n\"text-native\" = \"0.2\"\n",
        "[dependencies]\nfonts = { package = \"text-native\", path = \"../x\" }\n",
        "[dependencies.text-native]\npath = \"../text-native\"\n",
        "[dependencies.fonts]\r\npackage = \"text-native\"\r\n",
        "[target.'cfg(unix)'.dependencies]\ntext-native = \"0.2\"\n",
        "[target.'cfg(unix)'.dependencies.text-native]\nversion = \"0.2\"\n",
        "[build-dependencies]\ntext-native = \"0.2\"\n",
        "[dependencies]\nw = { version = \"1\", features = [\n  \"A\",\n] }\ntext-native = \"0.2\"\n",
    ];
    for manifest in spellings {
        assert!(
            dependencies(manifest)
                .iter()
                .any(|dependency| dependency.name == "text-native"),
            "missed text-native in {manifest:?}"
        );
    }
}

#[test]
fn scanner_ignores_dev_dependencies_and_comments() {
    let manifest = "[package]\nname = \"x\"\n# text-native = \"0.2\"\n\
                    [dev-dependencies]\ntext-native = \"0.2\"\n\
                    [dependencies]\na = { path = \"../a\" } # text-native\n";
    assert_eq!(
        dependencies(manifest),
        vec![Dependency {
            name: "a".to_string(),
            path: Some("../a".to_string()),
        }]
    );
}
