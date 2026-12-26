#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # Every file a package names is read from inside that package (#22496)
//!
//! A package is a directory someone else wrote. Its `mosaic-package.toml`
//! and its `src/*.mil` and `src/*.mll` can be symbolic links, and a link
//! can point anywhere on the machine. Before #22496:
//!
//! - `build()` read a dependency's manifest wherever its link led, with no
//!   size limit, and a parse failure quoted the first line of what it read.
//!   A manifest linked to a file holding `SECRET_TOKEN_hunter2` printed the
//!   secret in the error (CWE-200, CWE-59, CWE-22).
//! - `build()` read the user's manifest with no size limit and without
//!   checking it was a regular file, so a FIFO blocked it for ever
//!   (CWE-400, CWE-835).
//! - The resolve path read any manifest on the search path wherever its
//!   link led, and used it: a package whose manifest linked to a manifest
//!   outside it resolved from the outside file.
//! - A `.mil` or `.mll` link to a file that does not exist was let through
//!   as "missing" instead of refused.
//!
//! | CWE     | attack                                            | test |
//! |---------|---------------------------------------------------|------|
//! | CWE-200 | a dependency manifest linked to a secret file     | `build_refuses_a_manifest_link_out_of_its_package` |
//! | CWE-22  | a manifest on the search path linked outside      | `a_manifest_link_out_of_its_package_is_not_read` |
//! | CWE-59  | a `.mil` linked outside its package               | `a_mil_link_out_of_the_package_is_refused` |
//! | CWE-59  | a `.mll` linked to nothing                        | `a_dangling_source_link_is_refused` |
//! | CWE-203 | an escape and a link to nothing told apart        | `an_escape_and_a_link_to_nothing_read_the_same` |
//! | CWE-400 | a dependency manifest one byte over 256 KiB       | `build_refuses_a_dependency_manifest_one_byte_over_the_limit` |
//! | CWE-770 | many dependency manifests, each under the limit   | `build_charges_every_manifest_against_one_read_limit` |
//! | CWE-835 | a FIFO as the user's manifest                     | `build_refuses_a_fifo_user_manifest` |
//! | CWE-59  | the user's manifest linked to nothing             | `build_refuses_a_dangling_user_manifest` |
//! | CWE-209 | a parse error quoting a 200,000-byte line         | `build_stores_a_bounded_manifest_error` |
//! | CWE-59  | a manifest on the search path linked to nothing   | `a_dangling_manifest_link_on_the_search_path_is_reported` |
//!
//! Each test has a control beside the attack: the same shape kept inside
//! the package, or at the limit, still works. A refusal that fired on
//! every input would fail the control.
#![cfg(unix)] // Symbolic links and FIFOs as these tests make them are Unix.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use mosaic_package_resolver::{
    build, build_with_read_limit, LayoutPackageResolver, LayoutResolveError, ResolveError,
    MAX_ERROR_DETAIL_BYTES, MAX_MANIFEST_BYTES,
};
use moslayout_compiler::LayoutDef;
use tempfile::TempDir;

/// What the out-of-package file holds. It must never appear in an error.
const SECRET: &str = "SECRET_TOKEN_hunter2 value";

/// A manifest for `name`, exporting `exports` and depending on `deps`
/// (each at `^0.1.0`), with `pad` extra bytes in its description (which is
/// never empty: the manifest parser requires one).
fn manifest(name: &str, exports: &[&str], deps: &[&str], pad: usize) -> String {
    let exports = exports
        .iter()
        .map(|e| format!("\"{e}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let deps: String = deps.iter().map(|d| format!("{d} = \"0.1.0\"\n")).collect();
    format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\ndescription = \"t{}\"\n\
         license = \"MIT\"\n\n[components]\nexports = [{exports}]\n\n\
         [dependencies]\n{deps}\n[kernel]\nversion = \"1\"\n",
        "d".repeat(pad)
    )
}

/// [`manifest`] padded to exactly `size` bytes.
fn manifest_of_size(name: &str, exports: &[&str], size: u64) -> String {
    let bare = manifest(name, exports, &[], 0);
    let text = manifest(name, exports, &[], size as usize - bare.len());
    assert_eq!(text.len() as u64, size);
    text
}

/// A user package at `root/user` depending on each of `deps`, and an empty
/// `root/packages` search root. Returns (user, packages).
fn user_depending_on(root: &Path, deps: &[&str]) -> (PathBuf, PathBuf) {
    let user = root.join("user");
    let packages = root.join("packages");
    fs::create_dir_all(&user).unwrap();
    fs::create_dir_all(&packages).unwrap();
    fs::write(
        user.join("mosaic-package.toml"),
        manifest("mosaic-pkg-user", &[], deps, 0),
    )
    .unwrap();
    (user, packages)
}

/// A file outside every package, holding [`SECRET`].
fn secret_file(root: &Path) -> PathBuf {
    let outside = root.join("elsewhere-dir");
    fs::create_dir_all(&outside).unwrap();
    let secret = outside.join("secret.txt");
    fs::write(&secret, format!("{SECRET}\n")).unwrap();
    secret
}

/// Neither way of printing `error` may contain [`SECRET`], or name the
/// file it is in: where a link points is the package author's question
/// about this machine (#22496 review).
fn assert_no_secret(error: &impl std::fmt::Debug, shown: &str) {
    let debug = format!("{error:?}");
    for leak in ["hunter2", "secret.txt", "elsewhere-dir"] {
        assert!(!shown.contains(leak), "Display leaks {leak}: {shown}");
        assert!(!debug.contains(leak), "Debug leaks {leak}: {debug}");
    }
}

// ---------------------------------------------------------------------------
// build()
// ---------------------------------------------------------------------------

#[test]
fn build_refuses_a_dependency_manifest_one_byte_over_the_limit() {
    for (size, accepted) in [(MAX_MANIFEST_BYTES, true), (MAX_MANIFEST_BYTES + 1, false)] {
        let tmp = TempDir::new().unwrap();
        let (user, packages) = user_depending_on(tmp.path(), &["mosaic-pkg-dep"]);
        let dep = packages.join("mosaic-pkg-dep");
        fs::create_dir_all(&dep).unwrap();
        fs::write(
            dep.join("mosaic-package.toml"),
            manifest_of_size("mosaic-pkg-dep", &["Dep"], size),
        )
        .unwrap();
        match build(&user, &[packages]) {
            Ok(resolver) => {
                assert!(accepted, "{size} bytes must be refused");
                assert!(resolver.knows("Dep"));
            }
            Err(ResolveError::BadDependencyManifest { package, error }) => {
                assert!(!accepted, "{size} bytes must be read: {error}");
                assert_eq!(package, "mosaic-pkg-dep");
                assert!(
                    error.contains("larger than the 262144-byte limit"),
                    "{error}"
                );
            }
            Err(other) => panic!("expected BadDependencyManifest, got {other:?}"),
        }
    }
}

/// The attack and its control: a dependency's manifest linked to a secret
/// outside the package is refused without being read; linked to another
/// file inside the package, it works.
#[test]
fn build_refuses_a_manifest_link_out_of_its_package() {
    let tmp = TempDir::new().unwrap();
    let secret = secret_file(tmp.path());
    let (user, packages) = user_depending_on(tmp.path(), &["mosaic-pkg-dep"]);
    let dep = packages.join("mosaic-pkg-dep");
    fs::create_dir_all(&dep).unwrap();
    symlink(&secret, dep.join("mosaic-package.toml")).unwrap();

    let error =
        build(&user, std::slice::from_ref(&packages)).expect_err("an escaping manifest is refused");
    match &error {
        ResolveError::BadDependencyManifest { package, error } => {
            assert_eq!(package, "mosaic-pkg-dep");
            assert!(error.contains("outside its package"), "{error}");
        }
        other => panic!("expected BadDependencyManifest, got {other:?}"),
    }
    assert_no_secret(&error, &error.to_string());

    // Control: the same link, to a manifest inside the package, is read.
    fs::remove_file(dep.join("mosaic-package.toml")).unwrap();
    fs::write(
        dep.join("real.toml"),
        manifest("mosaic-pkg-dep", &["Dep"], &[], 0),
    )
    .unwrap();
    symlink("real.toml", dep.join("mosaic-package.toml")).unwrap();
    let resolver = build(&user, &[packages]).expect("an in-package link is read");
    assert!(resolver.knows("Dep"));
}

/// The user's own manifest, linked outside the package, is refused too.
#[test]
fn build_refuses_a_user_manifest_link_out_of_its_package() {
    let tmp = TempDir::new().unwrap();
    let secret = secret_file(tmp.path());
    let user = tmp.path().join("user");
    fs::create_dir_all(&user).unwrap();
    symlink(&secret, user.join("mosaic-package.toml")).unwrap();
    let error = build(&user, &[]).expect_err("an escaping user manifest is refused");
    assert!(
        matches!(&error, ResolveError::BadDependencyManifest { package, error }
            if package == "<user>" && error.contains("outside its package")),
        "{error:?}"
    );
    assert_no_secret(&error, &error.to_string());
}

/// A user manifest that is a link to nothing is refused, not taken for a
/// package with no manifest (which builds an empty resolver).
#[test]
fn build_refuses_a_dangling_user_manifest() {
    let tmp = TempDir::new().unwrap();
    let user = tmp.path().join("user");
    fs::create_dir_all(&user).unwrap();
    symlink(
        tmp.path().join("gone.toml"),
        user.join("mosaic-package.toml"),
    )
    .unwrap();
    match build(&user, &[]) {
        Err(ResolveError::BadDependencyManifest { package, error }) => {
            assert_eq!(package, "<user>");
            assert!(
                error.contains("resolves outside its package, or to nothing"),
                "{error}"
            );
        }
        other => panic!("expected BadDependencyManifest, got {other:?}"),
    }
    // Control: no manifest at all still builds, with no components.
    fs::remove_file(user.join("mosaic-package.toml")).unwrap();
    assert_eq!(build(&user, &[]).unwrap().component_count(), 0);
}

/// Opening a FIFO for reading blocks until something writes to it. The
/// build runs on its own thread so a regression fails after 20 s instead of
/// hanging the suite.
#[test]
fn build_refuses_a_fifo_user_manifest() {
    let tmp = TempDir::new().unwrap();
    let user = tmp.path().join("user");
    fs::create_dir_all(&user).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(user.join("mosaic-package.toml"))
        .status()
        .expect("mkfifo is part of every Unix this repository builds on");
    assert!(made.success());

    let (done, outcome) = mpsc::channel();
    let fifo_user = user.clone();
    std::thread::spawn(move || {
        let _ = done.send(build(&fifo_user, &[]).map(|_| ()));
    });
    let result = outcome
        .recv_timeout(Duration::from_secs(20))
        .expect("build() blocked on the FIFO for 20 s instead of refusing it");
    match result {
        Err(ResolveError::BadDependencyManifest { package, error }) => {
            assert_eq!(package, "<user>");
            assert!(error.contains("not a regular file"), "{error}");
        }
        other => panic!("expected BadDependencyManifest, got {other:?}"),
    }

    // Control: a regular manifest in the same place is read.
    let tmp = TempDir::new().unwrap();
    let (user, packages) = user_depending_on(tmp.path(), &[]);
    assert!(build(&user, &[packages]).is_ok());
}

/// `BadDependencyManifest.error` is public: a caller can log it without
/// going through `Display`, which bounds what it prints. So it is bounded
/// when it is stored. A manifest whose one 200,000-byte line fails to parse
/// gets a parse error quoting that line.
///
/// Two layers bound it, and this test asks only for the guarantee, not for
/// which layer supplied it:
///
/// | layer                    | what it does                                  |
/// |--------------------------|-----------------------------------------------|
/// | `mosaic-package-manifest` | quotes at most a prefix of the line, then `…` |
/// | this crate's `bounded_detail` | cuts anything still over the limit and says `N bytes omitted` |
///
/// Since the manifest crate shortens its own quote, the second layer does
/// not fire here; its cut is tested directly in `src/lib.rs` and in
/// `tests/error_bounds.rs`.
#[test]
fn build_stores_a_bounded_manifest_error() {
    let tmp = TempDir::new().unwrap();
    let (user, packages) = user_depending_on(tmp.path(), &["mosaic-pkg-dep"]);
    let dep = packages.join("mosaic-pkg-dep");
    fs::create_dir_all(&dep).unwrap();
    fs::write(dep.join("mosaic-package.toml"), "x".repeat(200_000)).unwrap();
    match build(&user, &[packages]) {
        Err(ResolveError::BadDependencyManifest { error, .. }) => {
            assert!(
                error.len() <= MAX_ERROR_DETAIL_BYTES + 64,
                "stored {} bytes",
                error.len()
            );
            // One line, naming the failure, and not carrying the line itself.
            assert!(!error.contains('\n'), "{error}");
            assert!(error.contains("syntax error"), "{error}");
            assert!(!error.contains(&"x".repeat(1024)), "{error}");
        }
        other => panic!("expected BadDependencyManifest, got {other:?}"),
    }
}

/// Every manifest `build` reads, the user's included, is charged against
/// one total. At exactly the total, it builds; one byte less, the last
/// dependency read is refused.
#[test]
fn build_charges_every_manifest_against_one_read_limit() {
    let tmp = TempDir::new().unwrap();
    let deps = ["mosaic-pkg-a", "mosaic-pkg-b", "mosaic-pkg-c"];
    let (user, packages) = user_depending_on(tmp.path(), &deps);
    let mut total = fs::metadata(user.join("mosaic-package.toml"))
        .unwrap()
        .len() as usize;
    for (i, dep) in deps.iter().enumerate() {
        let dir = packages.join(dep);
        fs::create_dir_all(&dir).unwrap();
        let text = manifest(dep, &[&format!("C{i}")], &[], 1_000);
        total += text.len();
        fs::write(dir.join("mosaic-package.toml"), text).unwrap();
    }

    let resolver = build_with_read_limit(&user, std::slice::from_ref(&packages), total)
        .expect("exactly the limit is read");
    assert_eq!(resolver.component_count(), 3);

    match build_with_read_limit(&user, std::slice::from_ref(&packages), total - 1) {
        Err(ResolveError::ReadLimitExceeded { package, max }) => {
            assert_eq!(
                package, "mosaic-pkg-c",
                "dependencies are read in name order"
            );
            assert_eq!(max, total - 1);
        }
        other => panic!("expected ReadLimitExceeded, got {other:?}"),
    }

    // `build` itself has a limit: the resolver's default, 16 MiB.
    assert!(build(&user, &[packages]).is_ok());
}

// ---------------------------------------------------------------------------
// The resolve path
// ---------------------------------------------------------------------------

const PKG: &str = "mosaic-pkg-links";

/// `root/PKG`, exporting `C`, with a real manifest and sources.
fn write_package(root: &Path) -> PathBuf {
    let pkg = root.join(PKG);
    fs::create_dir_all(pkg.join("src")).unwrap();
    fs::write(
        pkg.join("mosaic-package.toml"),
        manifest(PKG, &["C"], &[], 0),
    )
    .unwrap();
    fs::write(pkg.join("src/C.mil"), "component C { }").unwrap();
    fs::write(
        pkg.join("src/C.mll"),
        "layout C { Column { Text ( content: \"x\" ) } }",
    )
    .unwrap();
    pkg
}

fn resolve(search_root: &Path) -> Result<LayoutDef, LayoutResolveError> {
    let ast = moslayout_compiler::parse_layout(&format!("layout Demo {{ pkg::{PKG}::C {{ }} }}"))
        .expect("consumer parses");
    let mut layout = moslayout_compiler::analyze(&ast).expect("consumer analyzes");
    LayoutPackageResolver::new(vec![search_root.to_path_buf()]).resolve(&mut layout)?;
    Ok(layout)
}

/// A package whose manifest links to a *valid* manifest outside it: before
/// #22496 the resolver read the outside file and resolved from it. Now the
/// outside file is not read, and the refusal says why.
#[test]
fn a_manifest_link_out_of_its_package_is_not_read() {
    let tmp = TempDir::new().unwrap();
    let search = tmp.path().join("packages");
    let pkg = write_package(&search);
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::rename(
        pkg.join("mosaic-package.toml"),
        outside.join("mosaic-package.toml"),
    )
    .unwrap();
    symlink(
        outside.join("mosaic-package.toml"),
        pkg.join("mosaic-package.toml"),
    )
    .unwrap();

    match resolve(&search) {
        Err(LayoutResolveError::IoError { path, detail, .. }) => {
            assert_eq!(path, pkg.join("mosaic-package.toml"));
            assert!(detail.contains("outside its package"), "{detail}");
        }
        other => panic!("expected IoError, got {other:?}"),
    }

    // Control: linked to a manifest inside the package, it resolves.
    fs::remove_file(pkg.join("mosaic-package.toml")).unwrap();
    fs::copy(outside.join("mosaic-package.toml"), pkg.join("real.toml")).unwrap();
    symlink("real.toml", pkg.join("mosaic-package.toml")).unwrap();
    let layout = resolve(&search).expect("an in-package manifest link resolves");
    assert_eq!(layout.root.tag, "Column");
}

/// A manifest on the search path that is a link to nothing is refused and
/// reported, not skipped as if the directory held no package.
#[test]
fn a_dangling_manifest_link_on_the_search_path_is_reported() {
    let tmp = TempDir::new().unwrap();
    let search = tmp.path().join("packages");
    let pkg = write_package(&search);
    fs::remove_file(pkg.join("mosaic-package.toml")).unwrap();
    symlink(
        tmp.path().join("gone.toml"),
        pkg.join("mosaic-package.toml"),
    )
    .unwrap();
    match resolve(&search) {
        Err(LayoutResolveError::IoError { path, detail, .. }) => {
            assert_eq!(path, pkg.join("mosaic-package.toml"));
            assert!(
                detail.contains("resolves outside its package, or to nothing"),
                "{detail}"
            );
        }
        other => panic!("expected IoError, got {other:?}"),
    }
}

/// `.mll` links were tested before #22496; `.mil` links were not.
#[test]
fn a_mil_link_out_of_the_package_is_refused() {
    let tmp = TempDir::new().unwrap();
    let search = tmp.path().join("packages");
    let pkg = write_package(&search);
    let secret = secret_file(tmp.path());
    fs::remove_file(pkg.join("src/C.mil")).unwrap();
    symlink(&secret, pkg.join("src/C.mil")).unwrap();

    let error = resolve(&search).expect_err("an escaping .mil is refused");
    match &error {
        LayoutResolveError::SymlinkEscape { attempted, .. } => {
            assert_eq!(attempted, &pkg.join("src/C.mil"));
        }
        other => panic!("expected SymlinkEscape, got {other:?}"),
    }
    assert_no_secret(&error, &error.to_string());

    // Control: a .mil linked inside the package resolves.
    fs::remove_file(pkg.join("src/C.mil")).unwrap();
    fs::write(pkg.join("src/real.mil"), "component C { }").unwrap();
    symlink("real.mil", pkg.join("src/C.mil")).unwrap();
    assert!(resolve(&search).is_ok());
}

/// A link to nothing is refused, not reported as a missing file: where it
/// points is not inside the package, and a file created there later would
/// be read. A file that is simply absent is still missing.
#[test]
fn a_dangling_source_link_is_refused() {
    let tmp = TempDir::new().unwrap();
    let search = tmp.path().join("packages");
    let pkg = write_package(&search);
    fs::remove_file(pkg.join("src/C.mll")).unwrap();
    symlink(tmp.path().join("not-yet-there.mll"), pkg.join("src/C.mll")).unwrap();

    match resolve(&search) {
        Err(LayoutResolveError::SymlinkEscape { attempted, .. }) => {
            assert_eq!(attempted, pkg.join("src/C.mll"));
        }
        other => panic!("expected SymlinkEscape, got {other:?}"),
    }

    // Control: with no link at all, the file is missing, as before.
    fs::remove_file(pkg.join("src/C.mll")).unwrap();
    assert!(matches!(
        resolve(&search),
        Err(LayoutResolveError::ComponentSourceMissing { .. })
    ));
}

/// The errors for a link out of the package and a link to nothing are the
/// same text (#22496 review). If they differed, a package could link to
/// `/home/alice/.ssh/id_ed25519` and learn from the error whether the
/// machine resolving it has that file (CWE-203).
#[test]
fn an_escape_and_a_link_to_nothing_read_the_same() {
    let shown = |target: &str| {
        let tmp = TempDir::new().unwrap();
        let search = tmp.path().join("packages");
        let pkg = write_package(&search);
        let secret = secret_file(tmp.path());
        fs::remove_file(pkg.join("src/C.mil")).unwrap();
        symlink(secret.with_file_name(target), pkg.join("src/C.mil")).unwrap();
        let error = resolve(&search).expect_err("refused");
        // The temporary directory differs per run; the rest must not.
        error
            .to_string()
            .replace(&tmp.path().display().to_string(), "<tmp>")
    };
    assert_eq!(shown("secret.txt"), shown("no-such-file.txt"));

    // The same for a dependency's manifest in `build()`.
    let built = |target: &str| {
        let tmp = TempDir::new().unwrap();
        let secret = secret_file(tmp.path());
        let (user, packages) = user_depending_on(tmp.path(), &["mosaic-pkg-dep"]);
        let dep = packages.join("mosaic-pkg-dep");
        fs::create_dir_all(&dep).unwrap();
        symlink(
            secret.with_file_name(target),
            dep.join("mosaic-package.toml"),
        )
        .unwrap();
        let error = build(&user, &[packages]).expect_err("refused");
        format!("{error:?}").replace(&tmp.path().display().to_string(), "<tmp>")
    };
    assert_eq!(built("secret.txt"), built("no-such-file.txt"));
}
