#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # What a resolver reads is bounded in total (#22377, UI34 §5.1.1)
//!
//! Each package file is capped on its own (`MAX_SOURCE_BYTES`, 1 MiB;
//! `MAX_MANIFEST_BYTES`, 256 KiB), but nothing capped the total. A
//! component's `.mil` was compiled twice, once for its interface and once
//! when it was loaded, and compiling costs about 1.2 s per MiB in a release
//! build (4.6 s in debug). So 1,024 components of 1 MiB could take hours.
//! Now each file is read and compiled at most once per resolver, and every
//! read is charged against `max_read_bytes` before it is compiled.
//!
//! | CWE     | attack                                              | test |
//! |---------|-----------------------------------------------------|------|
//! | CWE-400 | a `.mil` compiled twice                              | `each_file_is_read_once_*` |
//! | CWE-770 | many large files, no total                           | `many_large_*` |
//! | CWE-400 | a file past the limit compiled before it is refused  | `a_file_past_the_limit_*` |
//! | CWE-770 | a manifest past the limit                            | `a_manifest_past_*` |
//!
//! Because a file is charged its exact length once, the boundary is the
//! sum of the package's file sizes. A file read twice would push the
//! exact sum one file over.

use std::fs;
use std::path::Path;

use mosaic_package_resolver::{
    BudgetExceeded, BudgetLimit, LayoutPackageResolver, LayoutResolveError, ResolveBudget,
};
use moslayout_compiler::LayoutDef;
use tempfile::TempDir;

const PKG: &str = "mosaic-pkg-reads";
const ONE_MEGABYTE: usize = 1 << 20;

/// Write `PKG` with `components` (name, `.mil`, `.mll`), and return the
/// bytes of every file written: the manifest and each source.
fn write_package(root: &Path, components: &[(&str, String, String)]) -> usize {
    let pkg = root.join(PKG);
    fs::create_dir_all(pkg.join("src")).unwrap();
    let exports = components
        .iter()
        .map(|(name, _, _)| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let manifest = format!(
        "[package]\nname = \"{PKG}\"\nversion = \"0.1.0\"\ndescription = \"t\"\n\
         license = \"MIT\"\n\n[components]\nexports = [{exports}]\n\n\
         [dependencies]\n\n[kernel]\nversion = \"1\"\n"
    );
    fs::write(pkg.join("mosaic-package.toml"), &manifest).unwrap();
    let mut total = manifest.len();
    for (name, mil, mll) in components {
        fs::write(pkg.join(format!("src/{name}.mil")), mil).unwrap();
        fs::write(pkg.join(format!("src/{name}.mll")), mll).unwrap();
        total += mil.len() + mll.len();
    }
    total
}

fn with_reads(max_read_bytes: usize) -> ResolveBudget {
    ResolveBudget {
        max_read_bytes,
        ..ResolveBudget::DEFAULT
    }
}

/// Resolve each of `consumers`, in order, with one resolver under
/// `budget`, on a 1 MB stack.
fn resolve_all(
    root: &Path,
    consumers: Vec<String>,
    budget: ResolveBudget,
) -> Vec<Result<LayoutDef, LayoutResolveError>> {
    let root = root.to_path_buf();
    std::thread::Builder::new()
        .stack_size(ONE_MEGABYTE)
        .spawn(move || {
            let resolver = LayoutPackageResolver::new(vec![root]).with_budget(budget);
            consumers
                .into_iter()
                .map(|consumer| {
                    let ast = moslayout_compiler::parse_layout(&consumer).expect("consumer parses");
                    let mut layout = moslayout_compiler::analyze(&ast).expect("consumer analyzes");
                    resolver.resolve(&mut layout).map(|()| layout)
                })
                .collect()
        })
        .unwrap()
        .join()
        .expect("resolution must not panic")
}

fn resolve(
    root: &Path,
    consumer: &str,
    budget: ResolveBudget,
) -> Result<LayoutDef, LayoutResolveError> {
    resolve_all(root, vec![consumer.to_string()], budget)
        .pop()
        .unwrap()
}

fn exceeded(result: Result<LayoutDef, LayoutResolveError>) -> BudgetExceeded {
    match result {
        Err(LayoutResolveError::BudgetExceeded(e)) => *e,
        other => panic!("expected BudgetExceeded, got {other:?}"),
    }
}

fn consumer(call: &str) -> String {
    format!("layout Demo {{ pkg::{PKG}::{call} }}")
}

/// `Outer` mounts `Inner` twice. Loading `Outer` loads `Inner`'s interface
/// (to check `Outer`'s call sites), and inlining loads `Inner` itself: two
/// reads of `Inner.mil` before, one now.
fn outer_and_inner() -> Vec<(&'static str, String, String)> {
    vec![
        (
            "Outer",
            "component Outer { }".to_string(),
            "layout Outer { Column { Inner ( label: \"a\" ) Inner ( label: \"b\" ) } }".to_string(),
        ),
        (
            "Inner",
            "component Inner { slot label : text ; }".to_string(),
            "layout Inner { Text ( content: slot: label ) }".to_string(),
        ),
    ]
}

#[test]
fn the_default_read_limit_is_16_mib() {
    assert_eq!(ResolveBudget::DEFAULT.max_read_bytes, 16 << 20);
}

/// The exact sum of the package's files is enough, and one byte less is
/// refused: every file is read, and none twice.
#[test]
fn each_file_is_read_once_at_the_exact_boundary() {
    let tmp = TempDir::new().unwrap();
    let total = write_package(tmp.path(), &outer_and_inner());
    let result = resolve(tmp.path(), &consumer("Outer"), with_reads(total));
    assert!(result.is_ok(), "{total} bytes must be enough: {result:?}");
    let error = exceeded(resolve(
        tmp.path(),
        &consumer("Outer"),
        with_reads(total - 1),
    ));
    assert_eq!((error.limit, error.max), (BudgetLimit::Reads, total - 1));
}

/// The total is per resolver: a second resolution reads nothing more.
#[test]
fn a_second_resolution_reads_nothing_again() {
    let tmp = TempDir::new().unwrap();
    let total = write_package(tmp.path(), &outer_and_inner());
    let results = resolve_all(
        tmp.path(),
        vec![
            consumer("Outer"),
            consumer("Outer"),
            consumer("Inner ( label: \"c\" )"),
        ],
        with_reads(total),
    );
    for result in results {
        assert!(result.is_ok(), "{result:?}");
    }
}

/// A file is charged before it is compiled. `Inner.mil` does not compile,
/// but with no room left to read it the error is the budget's, not the
/// compiler's: nothing past the limit was compiled.
#[test]
fn a_file_past_the_limit_is_refused_before_it_is_compiled() {
    let mut components = outer_and_inner();
    components[1].1 = "component Inner { slot label : ; }".to_string();
    let tmp = TempDir::new().unwrap();
    let total = write_package(tmp.path(), &components);
    let inner = components[1].1.len() + components[1].2.len();
    // Room for everything but `Inner`'s files.
    let error = exceeded(resolve(
        tmp.path(),
        &consumer("Outer"),
        with_reads(total - inner),
    ));
    assert_eq!(error.limit, BudgetLimit::Reads);
    // The walk that asked fills in its own mount chain: `Outer`, mounting
    // `Inner`.
    assert_eq!(
        error.mount_chain,
        [
            (PKG.to_string(), "Outer".to_string()),
            (PKG.to_string(), "Inner".to_string())
        ]
    );
    // With room, the same layout fails to compile.
    let result = resolve(tmp.path(), &consumer("Outer"), with_reads(total));
    assert!(
        matches!(
            result,
            Err(LayoutResolveError::NestedCompileError { ref component, .. }) if component == "Inner"
        ),
        "{result:?}"
    );
}

/// Twelve components with 256 KiB interfaces each under a 1 MiB limit:
/// refused after about four, not compiled through. The error names the
/// component whose file was refused.
#[test]
fn many_large_files_are_refused_once_the_total_is_spent() {
    let slots: String = (0..12_000)
        .map(|k| format!("slot s{k} : text = \"v\" ;\n"))
        .collect();
    let names: Vec<String> = (0..12).map(|k| format!("Big{k}")).collect();
    let components: Vec<(&str, String, String)> = names
        .iter()
        .map(|name| {
            (
                name.as_str(),
                format!("component {name} {{\n{slots}}}"),
                format!("layout {name} {{ Text ( content: slot: s0 ) }}"),
            )
        })
        .collect();
    assert!(components[0].1.len() > 256 << 10);
    let tmp = TempDir::new().unwrap();
    let total = write_package(tmp.path(), &components);
    assert!(total > 3 << 20);
    let calls: String = names
        .iter()
        .map(|name| format!("pkg::{PKG}::{name} "))
        .collect();
    let layout = format!("layout Demo {{ Column {{ {calls}}} }}");
    let error = exceeded(resolve(tmp.path(), &layout, with_reads(1 << 20)));
    assert_eq!((error.limit, error.max), (BudgetLimit::Reads, 1 << 20));
    let Some((package, component)) = error.mount_chain.last() else {
        panic!("{:?}", error.mount_chain)
    };
    assert_eq!(package, PKG);
    assert!(names.contains(component), "{component}");
}

/// A manifest is charged too: one past the limit is refused, and the
/// package it declares is reported as over budget, not as missing. The
/// error names the mount that needed the manifest.
#[test]
fn a_manifest_past_the_limit_is_refused() {
    let tmp = TempDir::new().unwrap();
    let total = write_package(tmp.path(), &outer_and_inner());
    let manifest = fs::metadata(tmp.path().join(PKG).join("mosaic-package.toml"))
        .unwrap()
        .len() as usize;
    assert!(manifest < total);
    let error = exceeded(resolve(
        tmp.path(),
        &consumer("Outer"),
        with_reads(manifest - 1),
    ));
    assert_eq!((error.limit, error.max), (BudgetLimit::Reads, manifest - 1));
    assert_eq!(error.mount_chain, [(PKG.to_string(), "Outer".to_string())]);
}
