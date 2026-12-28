#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # What the resolver reads from a package (#22272 review, finding 3)
//!
//! A package is untrusted input, and its files are read before anything in
//! them is checked. Each read is bounded before it happens:
//!
//! | CWE     | attack                                   | bound                         |
//! |---------|------------------------------------------|-------------------------------|
//! | CWE-400 | a 1 MB manifest, re-read on every mount  | read once; ≤ 256 KiB          |
//! | CWE-770 | a huge `.mll` or `.mil`                   | ≤ 1 MiB, never read past it   |
//! | CWE-835 | a FIFO named `C.mll`: opening it blocks  | not a regular file: refused   |
//!
//! Every limit is tested at its exact boundary: the limit is read, one
//! byte more is refused, so an off-by-one in either direction fails.

use std::fs;
use std::path::{Path, PathBuf};

use mosaic_package_resolver::{
    LayoutPackageResolver, LayoutResolveError, MAX_MANIFEST_BYTES, MAX_SOURCE_BYTES,
};
use moslayout_compiler::LayoutDef;
use tempfile::TempDir;

const PKG: &str = "mosaic-pkg-files";

/// A manifest of exactly `size` bytes, padded in its description.
fn manifest_of_size(size: u64) -> String {
    let head = "[package]\nname = \"mosaic-pkg-files\"\nversion = \"0.1.0\"\ndescription = \"";
    let tail = "\"\nlicense = \"MIT\"\n\n[components]\nexports = [\"C\"]\n\n\
                [dependencies]\n\n[kernel]\nversion = \"1\"\n";
    let pad = size as usize - head.len() - tail.len();
    let manifest = format!("{head}{}{tail}", "d".repeat(pad));
    assert_eq!(manifest.len() as u64, size);
    manifest
}

/// `PKG` exporting `C`, whose layout is `Column { Text }` padded with
/// leading spaces to `mll_size` bytes.
fn write_package(root: &Path, manifest_size: u64, mll_size: u64) -> PathBuf {
    let pkg = root.join(PKG);
    fs::create_dir_all(pkg.join("src")).unwrap();
    fs::write(
        pkg.join("mosaic-package.toml"),
        manifest_of_size(manifest_size),
    )
    .unwrap();
    fs::write(pkg.join("src/C.mil"), "component C { }").unwrap();
    let body = "layout C { Column { Text ( content: \"x\" ) } }";
    let mll = format!("{}{body}", " ".repeat(mll_size as usize - body.len()));
    fs::write(pkg.join("src/C.mll"), mll).unwrap();
    pkg
}

fn consumer() -> LayoutDef {
    let ast = moslayout_compiler::parse_layout(&format!("layout Demo {{ pkg::{PKG}::C {{ }} }}"))
        .expect("consumer parses");
    moslayout_compiler::analyze(&ast).expect("consumer analyzes")
}

fn resolve(root: &Path) -> Result<LayoutDef, LayoutResolveError> {
    let mut layout = consumer();
    LayoutPackageResolver::new(vec![root.to_path_buf()]).resolve(&mut layout)?;
    Ok(layout)
}

/// The `IoError` a refused read reports: which file, and why.
fn io_error(result: Result<LayoutDef, LayoutResolveError>) -> (PathBuf, String) {
    match result {
        Err(LayoutResolveError::IoError { path, detail, .. }) => (path, detail),
        other => panic!("expected IoError, got {other:?}"),
    }
}

#[test]
fn a_manifest_at_the_limit_is_read_and_one_byte_more_is_refused() {
    let tmp = TempDir::new().unwrap();
    write_package(tmp.path(), MAX_MANIFEST_BYTES, 100);
    let layout = resolve(tmp.path()).expect("a manifest at the limit is read");
    assert_eq!(layout.root.tag, "Column");

    let tmp = TempDir::new().unwrap();
    let pkg = write_package(tmp.path(), MAX_MANIFEST_BYTES + 1, 100);
    let (path, detail) = io_error(resolve(tmp.path()));
    // The search found nothing else, so it names the file it could not
    // read instead of reporting the package as missing.
    assert_eq!(path, pkg.join("mosaic-package.toml"));
    assert!(
        detail.contains("larger than the 262144-byte limit"),
        "{detail}"
    );
    assert!(detail.contains(PKG), "{detail}");
}

#[test]
fn a_component_source_at_the_limit_is_read_and_one_byte_more_is_refused() {
    let tmp = TempDir::new().unwrap();
    write_package(tmp.path(), 300, MAX_SOURCE_BYTES);
    assert!(resolve(tmp.path()).is_ok());

    let tmp = TempDir::new().unwrap();
    let pkg = write_package(tmp.path(), 300, MAX_SOURCE_BYTES + 1);
    let (path, detail) = io_error(resolve(tmp.path()));
    assert_eq!(path, pkg.join("src/C.mll"));
    assert!(
        detail.contains("larger than the 1048576-byte limit"),
        "{detail}"
    );
}

/// A missing source is still reported as missing, not as an I/O failure.
#[test]
fn a_missing_source_is_still_component_source_missing() {
    let tmp = TempDir::new().unwrap();
    let pkg = write_package(tmp.path(), 300, 100);
    fs::remove_file(pkg.join("src/C.mll")).unwrap();
    match resolve(tmp.path()) {
        Err(LayoutResolveError::ComponentSourceMissing { file, .. }) => {
            assert_eq!(file, pkg.join("src/C.mll"));
        }
        other => panic!("expected ComponentSourceMissing, got {other:?}"),
    }
}

/// Opening a FIFO for reading blocks until something writes to it, so a
/// package shipping one as a source would hang the compiler. It is refused
/// before it is opened. (If this regresses, the test hangs, not fails.)
#[cfg(unix)]
#[test]
fn a_fifo_source_is_refused_without_being_opened() {
    let tmp = TempDir::new().unwrap();
    let pkg = write_package(tmp.path(), 300, 100);
    let mll = pkg.join("src/C.mll");
    fs::remove_file(&mll).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(&mll)
        .status()
        .expect("mkfifo is part of every Unix this repository builds on");
    assert!(made.success());
    let (path, detail) = io_error(resolve(tmp.path()));
    assert_eq!(path, mll);
    assert!(detail.contains("not a regular file"), "{detail}");
}
