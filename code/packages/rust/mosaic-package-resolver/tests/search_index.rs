#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # The search path is read once per resolver (#22355)
//!
//! Every package lookup used to scan the whole search path: a `read_dir`
//! per root and a `stat` per entry. Successful lookups were cached;
//! misses were not, so each missing declared dependency rescanned:
//!
//! | CWE      | attack                                         | before (debug) |
//! |----------|------------------------------------------------|----------------|
//! | CWE-400  | 15,000 missing dependencies, 10 packages on the path    | 0.46 s |
//! | CWE-400  | the same, 200 packages                         | 4.7 s  |
//! | CWE-400  | the same, 1,000 packages                       | 34 s   |
//!
//! The cost was dependencies × packages. Now the path is scanned once
//! into a name → directory index, and every lookup, hit or miss, is a
//! hash lookup, so the cost is dependencies + packages.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use mosaic_package_resolver::{LayoutPackageResolver, LayoutResolveError};
use tempfile::TempDir;

fn manifest(name: &str, version: &str) -> String {
    format!(
        "[package]\nname = \"{name}\"\nversion = \"{version}\"\ndescription = \"t\"\n\
         license = \"MIT\"\n\n[components]\nexports = [\"Card\"]\n\n\
         [dependencies]\n\n[kernel]\nversion = \"1\"\n"
    )
}

fn write_package(root: &Path, dir: &str, name: &str, version: &str) {
    let pkg = root.join(dir);
    fs::create_dir_all(pkg.join("src")).unwrap();
    fs::write(pkg.join("mosaic-package.toml"), manifest(name, version)).unwrap();
    fs::write(pkg.join("src/Card.mil"), "component Card { }").unwrap();
    fs::write(pkg.join("src/Card.mll"), "layout Card { Spacer }").unwrap();
}

/// `i` in letters, since a kebab-case name may not hold a digit after a
/// hyphen.
fn letters(mut i: usize) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, (b'a' + (i % 26) as u8) as char);
        i /= 26;
        if i == 0 {
            return out;
        }
    }
}

/// A consumer declaring `missing` dependencies that no package on a
/// search path of `packages` packages provides; how long checking it took.
fn time_missing(packages: usize, missing: usize) -> Duration {
    let tmp = TempDir::new().unwrap();
    for i in 0..packages {
        let name = format!("mosaic-pkg-present-{}", letters(i));
        write_package(tmp.path(), &name, &name, "0.1.0");
    }
    let mut consumer = mosaic_package_manifest::parse(&manifest("consumer-app", "0.1.0")).unwrap();
    consumer.dependencies = (0..missing)
        .map(|i| {
            (
                format!("mosaic-pkg-missing-{}", letters(i)),
                "0.1.0".to_string(),
            )
        })
        .collect::<HashMap<_, _>>();
    let resolver = LayoutPackageResolver::new(vec![tmp.path().to_path_buf()]);
    let start = Instant::now();
    // A missing dependency is not this check's error: it is skipped.
    resolver
        .check_dependencies(&consumer, Path::new("consumer/mosaic-package.toml"))
        .unwrap();
    start.elapsed()
}

#[test]
fn missing_dependencies_cost_one_scan_not_one_each() {
    let best = |packages| {
        (0..3)
            .map(|_| time_missing(packages, 15_000))
            .min()
            .unwrap()
    };
    let few = best(10);
    let many = best(200);
    // Linear in packages per dependency, 20× the packages took 10× as
    // long. Now the packages are scanned once: allow 3×, plus the scan.
    let allowed = few * 3 + Duration::from_millis(300);
    assert!(
        many <= allowed,
        "200 packages took {many:?}, against {few:?} with 10 (allowed {allowed:?})"
    );
}

/// The index keeps the first package of a name in search-path order, as
/// the scan did: an earlier root shadows a later one.
#[test]
fn an_earlier_root_shadows_a_later_one() {
    let (first, second) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let name = "mosaic-pkg-shadowed";
    write_package(first.path(), name, name, "1.0.0");
    write_package(second.path(), name, name, "2.0.0");
    let mut consumer = mosaic_package_manifest::parse(&manifest("consumer-app", "0.1.0")).unwrap();
    consumer
        .dependencies
        .insert(name.to_string(), "2.0.0".to_string());
    let resolver = LayoutPackageResolver::new(vec![
        first.path().to_path_buf(),
        second.path().to_path_buf(),
    ]);
    let error = resolver
        .check_dependencies(&consumer, Path::new("consumer/mosaic-package.toml"))
        .expect_err("the first root's 1.0.0 is the one found");
    let LayoutResolveError::VersionMismatch(mismatch) = error else {
        panic!("expected VersionMismatch, got {error:?}");
    };
    assert_eq!(mismatch.found, "1.0.0");
    assert!(mismatch.found_at.starts_with(first.path()));
}

/// A package is found by its manifest's name, not its directory's.
#[test]
fn a_package_is_found_by_its_manifest_name() {
    let root = TempDir::new().unwrap();
    write_package(root.path(), "some-directory", "mosaic-pkg-named", "1.0.0");
    let mut consumer = mosaic_package_manifest::parse(&manifest("consumer-app", "0.1.0")).unwrap();
    consumer
        .dependencies
        .insert("mosaic-pkg-named".to_string(), "2.0.0".to_string());
    let error = LayoutPackageResolver::new(vec![root.path().to_path_buf()])
        .check_dependencies(&consumer, Path::new("consumer/mosaic-package.toml"))
        .expect_err("found, and 1.0.0 does not satisfy 2.0.0");
    assert!(
        matches!(error, LayoutResolveError::VersionMismatch(_)),
        "{error:?}"
    );
}

/// The search path is read once per resolver: a package added after the
/// first lookup is not seen by that resolver, only by a new one. A build
/// makes a resolver per run, so a run sees one consistent search path.
#[test]
fn the_search_path_is_read_once_per_resolver() {
    let root = TempDir::new().unwrap();
    let consumer_layout = || {
        let ast =
            moslayout_compiler::parse_layout("layout Demo { pkg::mosaic-pkg-late::Card }").unwrap();
        moslayout_compiler::analyze(&ast).unwrap()
    };
    let resolver = LayoutPackageResolver::new(vec![root.path().to_path_buf()]);
    let before = resolver.resolve(&mut consumer_layout());
    assert!(
        matches!(before, Err(LayoutResolveError::PackageNotFound { .. })),
        "{before:?}"
    );
    write_package(root.path(), "mosaic-pkg-late", "mosaic-pkg-late", "0.1.0");
    let again = resolver.resolve(&mut consumer_layout());
    assert!(
        matches!(again, Err(LayoutResolveError::PackageNotFound { .. })),
        "{again:?}"
    );
    let fresh = LayoutPackageResolver::new(vec![root.path().to_path_buf()]);
    fresh.resolve(&mut consumer_layout()).unwrap();
}

/// Of several manifests refused unread, the error names the first in
/// search-path order, as the per-lookup scan did.
#[test]
fn the_first_refused_manifest_is_the_one_reported() {
    let (first, second) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    for root in [first.path(), second.path()] {
        let dir = root.join("oversized");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("mosaic-package.toml"), "#".repeat(300 * 1024)).unwrap();
    }
    let ast =
        moslayout_compiler::parse_layout("layout Demo { pkg::mosaic-pkg-wanted::Card }").unwrap();
    let mut layout = moslayout_compiler::analyze(&ast).unwrap();
    let error = LayoutPackageResolver::new(vec![
        first.path().to_path_buf(),
        second.path().to_path_buf(),
    ])
    .resolve(&mut layout)
    .expect_err("nothing provides the package");
    let LayoutResolveError::IoError { path, .. } = &error else {
        panic!("expected IoError, got {error:?}");
    };
    assert!(path.starts_with(first.path()), "{path:?}");
}
