#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # A package's export list costs once, not once per mount (#22353)
//!
//! Every mount asks whether a tag names one of its package's exports
//! (to qualify a bare local reference) and, before this fix, copied the
//! whole export list to ask. Both scaled with the list's length, at every
//! mount and at every node:
//!
//! | CWE      | attack                                                | before        |
//! |----------|-------------------------------------------------------|---------------|
//! | CWE-1050 | 30,000 exports, an empty component mounted 10,000 times | 15.4 s release, against 0.2 s |
//!
//! The list itself is bounded only by the manifest's 256 KiB cap, about
//! 20,000 short names. Every limit of the budget allows this layout: the
//! work is in the bookkeeping, not the output. So the test compares the
//! same layout under a one-export manifest and a 20,000-export one; the
//! exports may cost a constant factor, not a factor of their count.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use mosaic_package_resolver::{LayoutPackageResolver, MAX_MANIFEST_BYTES};
use tempfile::TempDir;

const PKG: &str = "mosaic-pkg-exports";
/// The two shapes, both `Mid` mounting `Leaf` by bare local reference:
///
/// | shape | `Mid`'s leaves | consumer mounts of `Mid` | what is scanned per export check |
/// |-------|----------------|--------------------------|----------------------------------|
/// | many  | 100            | 100                      | every node of every mount (inlining) |
/// | wide  | 20,000         | 1                        | every node of one layout (binding check, which visits a layout once) |
#[derive(Clone, Copy)]
struct Shape {
    leaves: usize,
    mounts: usize,
}

const MANY: Shape = Shape {
    leaves: 100,
    mounts: 100,
};
const WIDE: Shape = Shape {
    leaves: 20_000,
    mounts: 1,
};

/// Write `PKG`, exporting `Mid`, `Leaf` and `padding` more names.
fn write_package(root: &Path, shape: Shape, padding: usize) {
    let pkg = root.join(PKG);
    fs::create_dir_all(pkg.join("src")).unwrap();
    let mut exports = vec!["\"Mid\"".to_string(), "\"Leaf\"".to_string()];
    exports.extend((0..padding).map(|i| format!("\"X{i}\"")));
    let manifest = format!(
        "[package]\nname = \"{PKG}\"\nversion = \"0.1.0\"\ndescription = \"t\"\n\
         license = \"MIT\"\n\n[components]\nexports = [{}]\n\n\
         [dependencies]\n\n[kernel]\nversion = \"1\"\n",
        exports.join(",")
    );
    assert!(
        manifest.len() as u64 <= MAX_MANIFEST_BYTES,
        "{} bytes",
        manifest.len()
    );
    fs::write(pkg.join("mosaic-package.toml"), manifest).unwrap();
    let leaves = "Leaf ".repeat(shape.leaves);
    for (name, mll) in [
        ("Mid", format!("layout Mid {{ Column {{ {leaves}}} }}")),
        ("Leaf", "layout Leaf { Spacer }".to_string()),
    ] {
        fs::write(
            pkg.join(format!("src/{name}.mil")),
            format!("component {name} {{ }}"),
        )
        .unwrap();
        fs::write(pkg.join(format!("src/{name}.mll")), mll).unwrap();
    }
}

/// Resolve the consumer against a package with `padding` extra exports,
/// and return how long it took.
fn time_with(shape: Shape, padding: usize) -> Duration {
    let tmp = TempDir::new().unwrap();
    write_package(tmp.path(), shape, padding);
    let mids = format!("pkg::{PKG}::Mid ").repeat(shape.mounts);
    let consumer = format!("layout Demo {{ Column {{ {mids}}} }}");
    let ast = moslayout_compiler::parse_layout(&consumer).unwrap();
    let mut layout = moslayout_compiler::analyze(&ast).unwrap();
    let resolver = LayoutPackageResolver::new(vec![tmp.path().to_path_buf()]);
    let start = Instant::now();
    resolver.resolve(&mut layout).unwrap();
    let took = start.elapsed();
    // The work really happened: every leaf was inlined.
    let mids = &layout.root.children;
    assert_eq!(mids.len(), shape.mounts);
    assert!(mids
        .iter()
        .all(|mid| mid.children.len() == shape.leaves
            && mid.children.iter().all(|l| l.tag == "Spacer")));
    took
}

/// The fastest of three runs, so a busy machine does not decide the result.
fn best(shape: Shape, padding: usize) -> Duration {
    (0..3).map(|_| time_with(shape, padding)).min().unwrap()
}

/// 20,000 exports may cost a constant factor over none, not one per export.
fn assert_constant_factor(shape: Shape, what: &str) {
    let baseline = best(shape, 0);
    let hostile = best(shape, 20_000);
    // Linear in the exports, this was 176× the baseline for `MANY`. Allow
    // 4×, plus the one-time cost of reading a 20,000-name manifest.
    let allowed = baseline * 4 + Duration::from_millis(500);
    assert!(
        hostile <= allowed,
        "{what}: 20,000 exports took {hostile:?}, against {baseline:?} with none \
         (allowed {allowed:?})"
    );
}

#[test]
fn many_mounts_of_a_package_cost_a_constant_factor_in_its_exports() {
    assert_constant_factor(MANY, "10,000 mounts");
}

#[test]
fn a_wide_package_layout_costs_a_constant_factor_in_its_exports() {
    assert_constant_factor(WIDE, "one layout of 20,000 local references");
}
