#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # What a package's name may cost (#22373, UI34 §5.1.1)
//!
//! Inlining writes the package's name into the tree after binding: every
//! unqualified reference `C` to one of the package's own exports becomes
//! `pkg::P::C`, and a repeat mount suffixes every part with `-mN`. Neither
//! was charged, and the manifest accepted a name of any length, so 30,000
//! local references under a 60,000-character name used 1.9 GB while 60 KB
//! was charged.
//!
//! | CWE     | attack                                            | test |
//! |---------|---------------------------------------------------|------|
//! | CWE-770 | local references qualified with the package name  | `qualified_local_references_*` |
//! | CWE-770 | a repeat mount's `-mN` part suffixes              | `a_repeat_mount_*` |
//! | CWE-770 | (no over-charge) an already-qualified reference    | `an_already_qualified_*` |
//! | CWE-789 | a package name past `MAX_PACKAGE_NAME_BYTES`      | `a_package_named_past_the_cap_*` |
//! | CWE-770 | the review's shape at the cap: many local references | `many_local_references_*` |
//!
//! The expected charges are computed from the layout text here, by the
//! rule UI34 states (a node's text is its tag, part name and props), not
//! read back from the resolver.

use std::fs;
use std::path::Path;

use mosaic_package_manifest::MAX_PACKAGE_NAME_BYTES;
use mosaic_package_resolver::{
    BudgetLimit, LayoutPackageResolver, LayoutResolveError, ResolveBudget,
};
use moslayout_compiler::LayoutDef;
use tempfile::TempDir;

const PKG: &str = "mosaic-pkg-names";
const ONE_MEGABYTE: usize = 1 << 20;

/// Write package `pkg` with `components`: (name, `.mil`, `.mll`).
fn write_package(root: &Path, pkg: &str, components: &[(&str, &str, String)]) {
    let dir = root.join("the-package");
    fs::create_dir_all(dir.join("src")).unwrap();
    let exports = components
        .iter()
        .map(|(name, _, _)| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    fs::write(
        dir.join("mosaic-package.toml"),
        format!(
            "[package]\nname = \"{pkg}\"\nversion = \"0.1.0\"\ndescription = \"t\"\n\
             license = \"MIT\"\n\n[components]\nexports = [{exports}]\n\n\
             [dependencies]\n\n[kernel]\nversion = \"1\"\n"
        ),
    )
    .unwrap();
    for (name, mil, mll) in components {
        fs::write(dir.join(format!("src/{name}.mil")), mil).unwrap();
        fs::write(dir.join(format!("src/{name}.mll")), mll).unwrap();
    }
}

/// Resolve `consumer` against package `pkg` under `budget`, on a 1 MB stack.
fn resolve(
    pkg: &str,
    components: Vec<(&'static str, &'static str, String)>,
    consumer: String,
    budget: ResolveBudget,
) -> Result<LayoutDef, LayoutResolveError> {
    let tmp = TempDir::new().unwrap();
    write_package(tmp.path(), pkg, &components);
    let root = tmp.path().to_path_buf();
    std::thread::Builder::new()
        .stack_size(ONE_MEGABYTE)
        .spawn(move || {
            let ast = moslayout_compiler::parse_layout(&consumer).expect("consumer parses");
            let mut layout = moslayout_compiler::analyze(&ast).expect("consumer analyzes");
            LayoutPackageResolver::new(vec![root])
                .with_budget(budget)
                .resolve(&mut layout)
                .map(|()| layout)
        })
        .unwrap()
        .join()
        .expect("resolution must not panic")
}

fn with_bytes(max_bytes: usize) -> ResolveBudget {
    ResolveBudget {
        max_bytes,
        ..ResolveBudget::DEFAULT
    }
}

fn bytes_refused(result: Result<LayoutDef, LayoutResolveError>) {
    match result {
        Err(LayoutResolveError::BudgetExceeded(e)) => assert_eq!(e.limit, BudgetLimit::Bytes),
        other => panic!("expected a byte refusal, got {other:?}"),
    }
}

/// Resolution fits at `charge` bytes and is refused at one byte less.
fn assert_boundary(
    pkg: &str,
    components: impl Fn() -> Vec<(&'static str, &'static str, String)>,
    consumer: &str,
    charge: usize,
) {
    let out = resolve(pkg, components(), consumer.to_string(), with_bytes(charge));
    assert!(out.is_ok(), "{charge} bytes must fit: {out:?}");
    bytes_refused(resolve(
        pkg,
        components(),
        consumer.to_string(),
        with_bytes(charge - 1),
    ));
}

/// `Outer` mounts its own package's `Inner` three times, unqualified. Each
/// reference is written as `pkg::<PKG>::Inner`.
///
/// ```text
/// Outer's copy:   Column (6) + 3 × Inner (5)                 = 21
/// qualification:  3 × ("pkg::" 5 + PKG + "::" 2)             = 3 × (7 + PKG)
/// Inner's copies: 3 × Box (3)                                =  9
/// ```
#[test]
fn qualified_local_references_are_charged_exactly() {
    let components = || {
        vec![
            (
                "Outer",
                "component Outer { }",
                "layout Outer { Column { Inner Inner Inner } }".to_string(),
            ),
            (
                "Inner",
                "component Inner { }",
                "layout Inner { Box }".to_string(),
            ),
        ]
    };
    let charge = 21 + 3 * (7 + PKG.len()) + 9;
    assert_boundary(
        PKG,
        components,
        &format!("layout Demo {{ pkg::{PKG}::Outer }}"),
        charge,
    );
}

/// The second mount of `Card` suffixes both of its parts with `-m2`.
///
/// ```text
/// each copy:  Column (6) + root (4) + Box (3) + label (5)  = 18, twice = 36
/// suffixes:   2 parts × "-m2" (3)                           =  6
/// ```
#[test]
fn a_repeat_mount_s_suffixes_are_charged_exactly() {
    let components = || {
        vec![(
            "Card",
            "component Card { }",
            "layout Card { Column [ root ] { Box [ label ] } }".to_string(),
        )]
    };
    assert_boundary(
        PKG,
        components,
        &format!("layout Demo {{ Column {{ pkg::{PKG}::Card pkg::{PKG}::Card }} }}"),
        36 + 6,
    );
}

/// Only unqualified references are qualified, and only those are charged:
/// `Outer` names `Inner` once bare and once already qualified.
///
/// ```text
/// Outer's copy:   Column (6) + Inner (5) + pkg::<PKG>::Inner (7 + PKG + 5)
/// qualification:  1 × (7 + PKG)
/// Inner's copies: 2 × Box (3)
/// ```
#[test]
fn an_already_qualified_reference_is_not_charged_again() {
    let components = || {
        vec![
            (
                "Outer",
                "component Outer { }",
                format!("layout Outer {{ Column {{ Inner pkg::{PKG}::Inner }} }}"),
            ),
            (
                "Inner",
                "component Inner { }",
                "layout Inner { Box }".to_string(),
            ),
        ]
    };
    let qualified = 7 + PKG.len();
    let charge = (6 + 5 + qualified + 5) + qualified + 2 * 3;
    assert_boundary(
        PKG,
        components,
        &format!("layout Demo {{ pkg::{PKG}::Outer }}"),
        charge,
    );
}

/// A repeat mount renames named nodes only, and not a root the caller
/// named: the caller names both mounts' roots, so only `label` is renamed.
///
/// ```text
/// each copy:  Column (6) + the caller's part + Box (3) + label (5) + Box (3)
/// suffix:     1 part × "-m2" (3)
/// ```
#[test]
fn a_repeat_mount_renames_only_parts_the_callee_named() {
    let components = || {
        vec![(
            "Card",
            "component Card { }",
            "layout Card { Column [ root ] { Box [ label ] Box } }".to_string(),
        )]
    };
    let copy = |part: &str| 6 + part.len() + 3 + 5 + 3;
    assert_boundary(
        PKG,
        components,
        &format!(
            "layout Demo {{ Column {{ pkg::{PKG}::Card [ first ] pkg::{PKG}::Card [ second ] }} }}"
        ),
        copy("first") + copy("second") + 3,
    );
}

/// A package whose manifest names it one byte past the cap is not a
/// package: its manifest is refused when the search path is read, so a
/// reference to that name finds nothing.
#[test]
fn a_package_named_past_the_cap_is_never_found() {
    let at = format!("a{}", "-b".repeat((MAX_PACKAGE_NAME_BYTES - 1) / 2));
    let at = format!("{at}{}", "a".repeat(MAX_PACKAGE_NAME_BYTES - at.len()));
    assert_eq!(at.len(), MAX_PACKAGE_NAME_BYTES);
    let past = format!("{at}a");
    let card = || {
        vec![(
            "Card",
            "component Card { }",
            "layout Card { Box }".to_string(),
        )]
    };

    let out = resolve(
        &at,
        card(),
        format!("layout Demo {{ pkg::{at}::Card }}"),
        ResolveBudget::DEFAULT,
    );
    assert!(out.is_ok(), "a name at the cap is found: {out:?}");

    let error = resolve(
        &past,
        card(),
        format!("layout Demo {{ pkg::{past}::Card }}"),
        ResolveBudget::DEFAULT,
    )
    .expect_err("a name past the cap is refused");
    assert!(
        // The name in the error is cut past 128 bytes (#22376).
        matches!(&error, LayoutResolveError::PackageNotFound { package }
            if *package == format!("{}… ({} bytes)", &past[..96], past.len())),
        "{error:?}"
    );
}

/// The review's shape, at the cap: 20,000 unqualified references to an
/// export, under a package name of 214 bytes. Each reference is charged
/// 221 bytes, so 4.4 MB of tags fit the default 8 MiB budget; with a 4 MiB
/// budget it is refused before the tags are written.
#[test]
fn many_local_references_under_the_longest_name_are_charged() {
    let name = format!("a{}", "-b".repeat((MAX_PACKAGE_NAME_BYTES - 1) / 2));
    let name = format!("{name}{}", "a".repeat(MAX_PACKAGE_NAME_BYTES - name.len()));
    let body = "C\n".repeat(20_000);
    let components = || {
        vec![
            (
                "W",
                "component W { }",
                format!("layout W {{ Column {{\n{body}}} }}"),
            ),
            ("C", "component C { }", "layout C { Box }".to_string()),
        ]
    };
    let consumer = format!("layout Demo {{ pkg::{name}::W }}");
    bytes_refused(resolve(
        &name,
        components(),
        consumer.clone(),
        with_bytes(4 << 20),
    ));
    let out = resolve(&name, components(), consumer, ResolveBudget::DEFAULT);
    assert!(out.is_ok(), "{out:?}");
}
