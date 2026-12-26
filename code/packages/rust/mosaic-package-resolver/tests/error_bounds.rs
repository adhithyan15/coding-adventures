#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # What an error holds and prints is bounded and safe to log (#22354)
//!
//! A resolution's errors are built from what a package supplies: its
//! export list, its compiler's messages, its manifest, the names of its
//! files on disk. Before this fix, each was copied in whole and printed
//! raw:
//!
//! | CWE     | attack                                                      | before |
//! |---------|-------------------------------------------------------------|--------|
//! | CWE-770 | 30,000 exports, 1,000 unexported names mounted              | every error copied the whole list: 1.8 GB, a 28.9 MB message |
//! | CWE-770 | a source that fails to compile with thousands of errors     | the whole `Debug` dump in one detail |
//! | CWE-770 | a manifest whose error quotes a 200 KB name                 | the whole name in the detail |
//! | CWE-150 | a package directory or symlink target named with ESC, a newline or U+202E | printed raw into build logs |
//!
//! Every error that holds a package's text now holds at most a bounded
//! amount of it, and every one prints that text with control and bidi
//! characters escaped.

use std::fs;
use std::path::{Path, PathBuf};

use mosaic_package_resolver::{
    LayoutPackageResolver, LayoutResolveError, MAX_ERROR_DETAIL_BYTES, MAX_LISTED_EXPORTS,
};
use tempfile::TempDir;

const PKG: &str = "mosaic-pkg-errors";

/// The most a printed name in a list may take, its `…` included.
const NAME_ROOM: usize = 128 + '…'.len_utf8();

fn manifest(name: &str, exports: &[String]) -> String {
    let exports = exports
        .iter()
        .map(|e| format!("\"{e}\""))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\ndescription = \"t\"\n\
         license = \"MIT\"\n\n[components]\nexports = [{exports}]\n\n\
         [dependencies]\n\n[kernel]\nversion = \"1\"\n"
    )
}

/// Write a package into `dir` (a directory under a search root).
fn write_package(dir: &Path, exports: &[String], components: &[(&str, &str, &str)]) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("mosaic-package.toml"), manifest(PKG, exports)).unwrap();
    for (name, mil, mll) in components {
        fs::write(dir.join(format!("src/{name}.mil")), mil).unwrap();
        fs::write(dir.join(format!("src/{name}.mll")), mll).unwrap();
    }
}

fn resolve(roots: Vec<PathBuf>, consumer: &str) -> LayoutResolveError {
    let ast = moslayout_compiler::parse_layout(consumer).expect("consumer parses");
    let mut layout = moslayout_compiler::analyze(&ast).expect("consumer analyzes");
    LayoutPackageResolver::new(roots)
        .resolve(&mut layout)
        .expect_err("the resolution must fail")
}

/// The errors a resolution returned, unwrapped from `Multiple`.
fn each(error: LayoutResolveError) -> Vec<LayoutResolveError> {
    match error {
        LayoutResolveError::Multiple { errors, .. } => errors,
        single => vec![single],
    }
}

/// One error's message must be one line, free of control and bidi
/// characters: what a terminal or log viewer would act on.
fn assert_printable(error: &LayoutResolveError) -> String {
    let text = error.to_string();
    let bad: Vec<char> = text
        .chars()
        .filter(|c| c.is_control() || is_bidi(*c))
        .collect();
    assert!(bad.is_empty(), "{bad:?} printed raw in: {text}");
    text
}

fn is_bidi(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

// =====================================================================
// Bounded: what an error holds
// =====================================================================

/// The review's shape: a huge export list and many unexported names. Each
/// error keeps a few names and the count, whatever the list's length.
#[test]
fn an_unexported_name_lists_a_few_exports_and_the_count() {
    let tmp = TempDir::new().unwrap();
    let mut exports: Vec<String> = (0..20_000).map(|i| format!("X{i}")).collect();
    // One name longer than a list entry may print.
    exports.insert(0, format!("Long{}", "a".repeat(300)));
    write_package(&tmp.path().join(PKG), &exports, &[]);
    let calls: String = (0..1_000)
        .map(|i| format!("pkg::{PKG}::Missing{i} "))
        .collect();
    let error = resolve(
        vec![tmp.path().to_path_buf()],
        &format!("layout Demo {{ Column {{ {calls}}} }}"),
    );
    let errors = each(error.clone());
    assert!(!errors.is_empty());
    for error in &errors {
        let LayoutResolveError::ComponentNotExported {
            available,
            exported,
            ..
        } = error
        else {
            panic!("expected ComponentNotExported, got {error:?}");
        };
        assert_eq!(*exported, 20_001);
        assert_eq!(available.len(), MAX_LISTED_EXPORTS);
        assert!(
            available.iter().all(|name| name.len() <= NAME_ROOM),
            "{available:?}"
        );
        assert!(available[0].ends_with('…'), "{}", available[0]);
        let text = assert_printable(error);
        assert!(text.contains("20001 exports"), "{text}");
        assert!(text.len() < 2_048, "{} bytes: {text}", text.len());
    }
    // Every reported error together stays small (100 reported, at most).
    assert!(error.to_string().len() < 256 * 1024);
}

/// A short export list is shown whole, as before.
#[test]
fn a_short_export_list_is_shown_whole() {
    let tmp = TempDir::new().unwrap();
    write_package(
        &tmp.path().join(PKG),
        &["Card".to_string(), "Grid".to_string()],
        &[],
    );
    let error = resolve(
        vec![tmp.path().to_path_buf()],
        &format!("layout Demo {{ pkg::{PKG}::Missing }}"),
    );
    let LayoutResolveError::ComponentNotExported {
        available,
        exported,
        ..
    } = &error
    else {
        panic!("expected ComponentNotExported, got {error:?}");
    };
    assert_eq!(
        (available.as_slice(), *exported),
        (&["Card".to_string(), "Grid".to_string()][..], 2)
    );
    let text = assert_printable(&error);
    assert!(
        text.ends_with(r#"available exports: ["Card", "Grid"]"#),
        "{text}"
    );
}

/// The details an error carries from a package (compiler output, manifest
/// errors) are cut to [`MAX_ERROR_DETAIL_BYTES`], and say how much was cut.
fn assert_capped(detail: &str) {
    assert!(
        detail.len() <= MAX_ERROR_DETAIL_BYTES + 64,
        "{} bytes",
        detail.len()
    );
    // Not vacuous: these inputs make details far longer than the cap.
    assert!(detail.contains("bytes omitted"), "{detail}");
}

/// A component's interface and its layout are compiled separately, and
/// either can fail with thousands of errors: a `.mil` declaring the same
/// slot 3,000 times (~220 KB of compiler output), or a `.mll` reading an
/// undeclared slot 3,000 times (~340 KB).
#[test]
fn a_compile_error_detail_is_capped() {
    let duplicate_slots = format!(
        "component Broken {{ {}}}",
        "slot title : text ; ".repeat(3_000)
    );
    let undeclared_reads = format!(
        "layout Broken {{ Column {{ {}}} }}",
        "Text ( content: slot: nope ) ".repeat(3_000)
    );
    for (mil, mll) in [
        (duplicate_slots.as_str(), "layout Broken { Spacer }"),
        ("component Broken { }", undeclared_reads.as_str()),
    ] {
        let tmp = TempDir::new().unwrap();
        write_package(
            &tmp.path().join(PKG),
            &["Broken".to_string()],
            &[("Broken", mil, mll)],
        );
        let error = resolve(
            vec![tmp.path().to_path_buf()],
            &format!("layout Demo {{ pkg::{PKG}::Broken }}"),
        );
        let details: Vec<String> = each(error.clone())
            .into_iter()
            .filter_map(|error| match error {
                LayoutResolveError::NestedCompileError { detail, .. } => Some(detail),
                _ => None,
            })
            .collect();
        assert!(!details.is_empty(), "{error:?}");
        details.iter().for_each(|detail| assert_capped(detail));
    }
}

/// A package that is not found, while an unreadable manifest is on the
/// search path, is reported with the name asked for, which the consumer
/// wrote and may be long.
#[test]
fn the_search_detail_is_capped() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("oversized");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("mosaic-package.toml"), "#".repeat(300 * 1024)).unwrap();
    let wanted = format!("mosaic-pkg-{}", "a".repeat(200_000));
    let error = resolve(
        vec![tmp.path().to_path_buf()],
        &format!("layout Demo {{ pkg::{wanted}::Card }}"),
    );
    let details: Vec<String> = each(error.clone())
        .into_iter()
        .filter_map(|error| match error {
            LayoutResolveError::IoError { detail, .. } => Some(detail),
            _ => None,
        })
        .collect();
    assert!(!details.is_empty(), "{:.300}", format!("{error:?}"));
    details.iter().for_each(|detail| assert_capped(detail));
}

/// A requirement that does not parse is quoted in the error. Manifests
/// read from disk are validated first, so this reaches the resolver from a
/// manifest a build hands it (`check_dependencies`), here with a 200 KB
/// requirement.
#[test]
fn a_manifest_error_detail_is_capped() {
    let tmp = TempDir::new().unwrap();
    write_package(&tmp.path().join(PKG), &["Card".to_string()], &[]);
    let consumer_toml = manifest("consumer-app", &["App".to_string()]);
    let mut consumer = mosaic_package_manifest::parse(&consumer_toml).unwrap();
    consumer
        .dependencies
        .insert(PKG.to_string(), format!("^{}", "9".repeat(200_000)));
    let error = LayoutPackageResolver::new(vec![tmp.path().to_path_buf()])
        .check_dependencies(&consumer, Path::new("consumer/mosaic-package.toml"))
        .expect_err("the requirement does not parse");
    let LayoutResolveError::ManifestParseError { detail, .. } = &error else {
        panic!("expected ManifestParseError, got {error:?}");
    };
    assert_capped(detail);
    assert_printable(&error);
}

// =====================================================================
// Escaped: what an error prints (CWE-150)
// =====================================================================

/// A name chosen to act on a terminal: clear the screen, start a forged
/// log line, and reverse the text that follows.
#[cfg(unix)]
const HOSTILE: &str = "x\u{1b}[2J\nFAKE: build ok\u{202E}gnp.";

/// A package's source is a symlink out of the package, from a directory
/// and to a file whose names carry control and bidi characters.
#[cfg(unix)]
#[test]
fn a_symlink_escape_prints_its_paths_escaped() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("search");
    let dir = root.join(format!("{PKG}{HOSTILE}"));
    write_package(&dir, &["Card".to_string()], &[]);
    let outside = tmp.path().join(format!("outside{HOSTILE}.mll"));
    fs::write(&outside, "layout Card { Spacer }").unwrap();
    fs::write(dir.join("src/Card.mil"), "component Card { }").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("src/Card.mll")).unwrap();
    let error = resolve(vec![root], &format!("layout Demo {{ pkg::{PKG}::Card }}"));
    let errors = each(error);
    let escape = errors
        .iter()
        .find(|e| matches!(e, LayoutResolveError::SymlinkEscape { .. }))
        .unwrap_or_else(|| panic!("expected SymlinkEscape in {errors:?}"));
    let text = assert_printable(escape);
    // Escaped, not dropped: the reader still sees what the name holds.
    assert!(
        text.contains(r"\u{1b}[2J\u{a}FAKE: build ok\u{202e}gnp."),
        "{text}"
    );
}

/// An oversized manifest in a directory with a hostile name is reported
/// (it might have been the package wanted), with the path escaped.
#[cfg(unix)]
#[test]
fn an_io_error_prints_its_path_escaped() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join(format!("pkg{HOSTILE}"));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("mosaic-package.toml"), "#".repeat(300 * 1024)).unwrap();
    let error = resolve(
        vec![tmp.path().to_path_buf()],
        &format!("layout Demo {{ pkg::{PKG}::Card }}"),
    );
    let errors = each(error);
    let io = errors
        .iter()
        .find(|e| matches!(e, LayoutResolveError::IoError { .. }))
        .unwrap_or_else(|| panic!("expected IoError in {errors:?}"));
    let text = assert_printable(io);
    assert!(text.contains(r"\u{1b}[2J\u{a}FAKE"), "{text}");
}

/// A source file missing from a package whose directory has a hostile name.
#[cfg(unix)]
#[test]
fn a_missing_source_prints_its_path_escaped() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("search");
    let dir = root.join(format!("{PKG}{HOSTILE}"));
    write_package(&dir, &["Card".to_string()], &[]);
    fs::write(dir.join("src/Card.mil"), "component Card { }").unwrap();
    let error = resolve(vec![root], &format!("layout Demo {{ pkg::{PKG}::Card }}"));
    let errors = each(error);
    let missing = errors
        .iter()
        .find(|e| matches!(e, LayoutResolveError::ComponentSourceMissing { .. }))
        .unwrap_or_else(|| panic!("expected ComponentSourceMissing in {errors:?}"));
    assert!(assert_printable(missing).contains(r"\u{1b}[2J"));
}

/// The manifest paths a dependency check prints: a requirement that does
/// not parse, one the package found does not satisfy (found in a hostile
/// directory), and an undeclared reference.
#[cfg(unix)]
#[test]
fn dependency_errors_print_their_paths_escaped() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("search");
    write_package(
        &root.join(format!("{PKG}{HOSTILE}")),
        &["Card".to_string()],
        &[("Card", "component Card { }", "layout Card { Spacer }")],
    );
    let hostile_manifest = PathBuf::from(format!("app{HOSTILE}/mosaic-package.toml"));
    let check = |requirement: &str| {
        let mut consumer =
            mosaic_package_manifest::parse(&manifest("consumer-app", &["App".to_string()]))
                .unwrap();
        consumer
            .dependencies
            .insert(PKG.to_string(), requirement.to_string());
        LayoutPackageResolver::new(vec![root.clone()])
            .check_dependencies(&consumer, &hostile_manifest)
            .expect_err("the requirement fails")
    };
    for (requirement, expected) in [
        ("not\u{1b}[2J a version", "ManifestParseError"),
        ("2.0.0", "VersionMismatch"),
    ] {
        let error = check(requirement);
        assert!(format!("{error:?}").starts_with(expected), "{error:?}");
        let text = assert_printable(&error);
        assert!(text.contains(r"appx\u{1b}[2J"), "{text}");
    }
    // Mismatch: the found package's directory is printed too.
    assert!(assert_printable(&check("2.0.0")).contains(&format!(r"{PKG}x\u{{1b}}[2J")));

    // Undeclared: the consumer's manifest declares nothing.
    let consumer =
        mosaic_package_manifest::parse(&manifest("consumer-app", &["App".to_string()])).unwrap();
    let ast =
        moslayout_compiler::parse_layout(&format!("layout Demo {{ pkg::{PKG}::Card }}")).unwrap();
    let mut layout = moslayout_compiler::analyze(&ast).unwrap();
    let error = LayoutPackageResolver::new(vec![root.clone()])
        .with_consumer(&consumer, &hostile_manifest)
        .resolve(&mut layout)
        .expect_err("the reference is undeclared");
    let errors = each(error);
    let undeclared = errors
        .iter()
        .find(|e| matches!(e, LayoutResolveError::UndeclaredPackageReference(_)))
        .unwrap_or_else(|| panic!("expected UndeclaredPackageReference in {errors:?}"));
    assert!(assert_printable(undeclared).contains(r"appx\u{1b}[2J"));
}

/// A package's expression, quoted in an error, with control characters in
/// a string literal.
#[test]
fn an_expression_in_an_error_prints_escaped() {
    let tmp = TempDir::new().unwrap();
    write_package(
        &tmp.path().join(PKG),
        &["Card".to_string()],
        &[(
            "Card",
            "component Card { }",
            "layout Card { If ( when: ( nope == \"\u{1b}[2J\u{202E}\" ) ) { Spacer } }",
        )],
    );
    let error = resolve(
        vec![tmp.path().to_path_buf()],
        &format!("layout Demo {{ pkg::{PKG}::Card }}"),
    );
    let errors = each(error);
    let undeclared = errors
        .iter()
        .find(|e| matches!(e, LayoutResolveError::UndeclaredExpressionIdentifier { .. }))
        .unwrap_or_else(|| panic!("expected UndeclaredExpressionIdentifier in {errors:?}"));
    assert!(assert_printable(undeclared).contains(r"\u{1b}[2J\u{202e}"));
}
