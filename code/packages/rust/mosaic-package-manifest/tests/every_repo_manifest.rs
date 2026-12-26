//! # Every `mosaic-package.toml` in this repository still loads
//!
//! The schema is closed (UI29 §4.2.1): an unknown table or key is an error,
//! nesting is limited, and a dotted key has at most four parts. Those rules
//! are only safe to ship if no real manifest breaks them, so this test
//! walks every tree where a `mosaic-package.toml` lives (the Mosaic
//! packages and programs, and the fixtures and conformance packages of the
//! `mosaic-*` Rust crates) and parses each one with the production
//! `parse_path`.
//!
//! It runs as part of this crate's own tests, so it runs whenever the
//! schema changes. A new manifest elsewhere that breaks the rules is caught
//! by its own package's build, which loads its manifest through the same
//! function.
//!
//! The walk reads only those trees, skips build output (`target`,
//! `node_modules`) and hidden directories, and never follows a symlink, so
//! it cannot wander out of the repository.

use std::path::{Path, PathBuf};

use mosaic_package_manifest::parse_path;

/// `code/packages/rust/mosaic-package-manifest` is four levels below the
/// repository root.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("repository root")
        .to_path_buf()
}

/// Collect every `mosaic-package.toml` under `dir`, depth first, sorted so
/// a failure names the same file on every machine.
fn manifests_under(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            manifests_under(&entry.path(), found);
        } else if kind.is_file() && name == "mosaic-package.toml" {
            found.push(entry.path());
        }
    }
}

#[test]
fn every_mosaic_package_toml_in_the_repository_parses() {
    let root = repo_root();
    let mut found = Vec::new();
    for tree in ["code/packages/mosaic", "code/programs/mosaic"] {
        manifests_under(&root.join(tree), &mut found);
    }
    // The emitters' fixtures and conformance packages are real manifests too.
    if let Ok(entries) = std::fs::read_dir(root.join("code/packages/rust")) {
        let mut crates: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter(|e| e.file_name().to_string_lossy().starts_with("mosaic-"))
            .map(|e| e.path())
            .collect();
        crates.sort();
        for dir in crates {
            manifests_under(&dir, &mut found);
        }
    }
    // A sparse checkout may hold no Mosaic trees at all; then there is
    // nothing to check, and saying so beats a vacuous pass.
    if found.is_empty() {
        eprintln!("not run: no mosaic-package.toml in this checkout");
        return;
    }
    let failures: Vec<String> = found
        .iter()
        .filter_map(|path| {
            parse_path(path).err().map(|e| {
                format!(
                    "{}: {e}",
                    path.strip_prefix(&root).unwrap_or(path).display()
                )
            })
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} manifests no longer load:\n{}",
        failures.len(),
        found.len(),
        failures.join("\n")
    );
    eprintln!("{} manifests parsed", found.len());
}
