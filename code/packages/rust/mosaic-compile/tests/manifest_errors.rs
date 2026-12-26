//! # A `--package-manifest` that does not load stops the build
//!
//! The manifest reader refuses a misspelled key by name. That is worth
//! nothing if the CLI then drops the manifest and compiles without it: the
//! author gets output, built as if the package declared nothing. So any
//! manifest that was asked for and cannot be loaded is an error, on every
//! backend.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn temporary_directory(label: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "mosaic-compile-manifest-{label}-{}-{n}",
        std::process::id()
    ));
    fs::create_dir(&path).expect("temporary directory");
    path
}

/// Compile the grid package's `Column` with `manifest`, on each backend that
/// reads the manifest and one that does not, and expect a refusal that
/// mentions `expected`.
fn every_backend_refuses(manifest: &Path, expected: &str) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("repository root")
        .join("code/packages/mosaic/mosaic-pkg-grid/src");
    let workspace = temporary_directory("out");
    for backend in ["html", "webcomponent", "react", "paint", "xaml", "swiftui"] {
        let output = workspace.join(format!("Column.{backend}"));
        let result = Command::new(env!("CARGO_BIN_EXE_mosaic-compile"))
            .args(["--backend", backend, "--interface"])
            .arg(source.join("Column.mil"))
            .arg("--layout")
            .arg(source.join("Column.mll"))
            .arg("--package-manifest")
            .arg(manifest)
            .arg("--output")
            .arg(&output)
            .output()
            .expect("run mosaic-compile");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert_eq!(result.status.code(), Some(1), "{backend}: {stderr}");
        assert!(stderr.contains(expected), "{backend}: {stderr}");
        assert!(!output.exists(), "{backend} wrote output anyway");
    }
    fs::remove_dir_all(workspace).ok();
}

#[test]
fn a_misspelled_key_stops_the_build() {
    let directory = temporary_directory("typo");
    let manifest = directory.join("mosaic-package.toml");
    fs::write(
        &manifest,
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\ndescription = \"d\"\n\
         licence = \"MIT\"\n[components]\nexports = [\"Column\"]\n[kernel]\nversion = \"1\"\n",
    )
    .unwrap();
    every_backend_refuses(
        &manifest,
        "`[package]` has no key `licence`; did you mean `license`?",
    );
    fs::remove_dir_all(directory).ok();
}

#[test]
fn a_manifest_that_is_not_there_stops_the_build() {
    let directory = temporary_directory("absent");
    every_backend_refuses(&directory.join("mosaic-pakage.toml"), "io error");
    fs::remove_dir_all(directory).ok();
}
