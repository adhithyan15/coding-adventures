#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # An error's names and call site are bounded (#22376, UI34 § "An error is bounded")
//!
//! #22354 capped an error's `detail`. What it left uncapped was every name
//! an error holds and every call-site path. Both come from package and
//! consumer text, and one `Multiple` error from 100 call sites under a
//! 720 KB path printed 72 MB.
//!
//! | CWE     | attack                                                   | test |
//! |---------|----------------------------------------------------------|------|
//! | CWE-770 | a 500 KB slot name left unbound at 150 call sites        | `a_slot_name_*` |
//! | CWE-770 | a 500 KB consumer layout name, 150 call sites            | `a_consumer_name_*` |
//! | CWE-770 | 150 call sites under a 720 KB path                       | `a_call_site_*` |
//! | CWE-770 | a 300 KB package name in a tag                           | `a_package_name_*` |
//! | CWE-770 | a 300 KB component name in a tag                         | `a_component_name_*` |
//! | CWE-770 | a 500 KB free identifier in an expression                | `an_identifier_*` |
//!
//! Each test bounds the error it gets field by field, and bounds its whole
//! printed form. The boundary tests pin that a 128-byte name is kept whole
//! and a 129-byte one is cut.

use std::fs;
use std::path::Path;

use mosaic_package_resolver::{
    LayoutPackageResolver, LayoutResolveError, MAX_CALL_SITE_SEGMENTS, MAX_ERROR_NAME_BYTES,
    MAX_REPORTED_ERRORS,
};
use tempfile::TempDir;

const PKG: &str = "mosaic-pkg-sizes";
const ONE_MEGABYTE: usize = 1 << 20;

/// The most one segment of a call site may take, its ` > ` included.
const SEGMENT_ROOM: usize = MAX_ERROR_NAME_BYTES + " > ".len();
/// The most a call site may take: its segments and the `… N more > ` note.
const CALL_SITE_ROOM: usize = MAX_CALL_SITE_SEGMENTS * SEGMENT_ROOM + 32;

fn write_package(root: &Path, components: &[(&str, &str, &str)]) {
    let pkg = root.join(PKG);
    fs::create_dir_all(pkg.join("src")).unwrap();
    let exports = components
        .iter()
        .map(|(name, _, _)| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    fs::write(
        pkg.join("mosaic-package.toml"),
        format!(
            "[package]\nname = \"{PKG}\"\nversion = \"0.1.0\"\ndescription = \"t\"\n\
             license = \"MIT\"\n\n[components]\nexports = [{exports}]\n\n\
             [dependencies]\n\n[kernel]\nversion = \"1\"\n"
        ),
    )
    .unwrap();
    for (name, mil, mll) in components {
        fs::write(pkg.join(format!("src/{name}.mil")), mil).unwrap();
        fs::write(pkg.join(format!("src/{name}.mll")), mll).unwrap();
    }
}

/// Resolve `consumer` against the components, on a 1 MB thread, and
/// return the error it must produce.
fn resolve_err(components: &[(&str, &str, &str)], consumer: String) -> LayoutResolveError {
    let tmp = TempDir::new().unwrap();
    write_package(tmp.path(), components);
    let root = tmp.path().to_path_buf();
    std::thread::Builder::new()
        .stack_size(ONE_MEGABYTE)
        .spawn(move || {
            let ast = moslayout_compiler::parse_layout(&consumer).expect("consumer parses");
            let mut layout = moslayout_compiler::analyze(&ast).expect("consumer analyzes");
            LayoutPackageResolver::new(vec![root])
                .resolve(&mut layout)
                .expect_err("the layout is broken")
        })
        .unwrap()
        .join()
        .expect("resolution must not panic")
}

/// The errors `error` holds: itself, or a `Multiple`'s list.
fn each(error: &LayoutResolveError) -> &[LayoutResolveError] {
    match error {
        LayoutResolveError::Multiple { errors, .. } => errors,
        single => std::slice::from_ref(single),
    }
}

fn assert_name(what: &str, name: &str) {
    assert!(
        name.len() <= MAX_ERROR_NAME_BYTES,
        "{what} holds {} bytes: {}…",
        name.len(),
        &name[..64.min(name.len())]
    );
}

/// Every name and call site in `error`, bounded; and its printed form at
/// most `per_error` bytes for each error it holds.
fn assert_bounded(error: &LayoutResolveError, per_error: usize) {
    for error in each(error) {
        match error {
            LayoutResolveError::SlotBindingMissing {
                consumer,
                package,
                component,
                slot,
                call_site,
                ..
            } => {
                assert_name("consumer", consumer);
                assert_name("package", package);
                assert_name("component", component);
                assert_name("slot", slot);
                assert!(call_site.len() <= CALL_SITE_ROOM, "{}", call_site.len());
            }
            LayoutResolveError::PackageNotFound { package } => assert_name("package", package),
            LayoutResolveError::ComponentNotExported {
                package, component, ..
            } => {
                assert_name("package", package);
                assert_name("component", component);
            }
            LayoutResolveError::UndeclaredExpressionIdentifier {
                package,
                component,
                identifier,
                ..
            } => {
                assert_name("package", package);
                assert_name("component", component);
                assert_name("identifier", identifier);
            }
            other => panic!("an error these tests do not build: {other:?}"),
        }
    }
    let printed = format!("{error}").len();
    let held = each(error).len();
    assert!(
        printed <= held * per_error,
        "{held} errors printed {printed} bytes"
    );
}

/// `n` call sites of `Card` under the consumer's `Column`.
fn consumer(name: &str, calls: usize) -> String {
    let call = format!("pkg::{PKG}::Card\n");
    format!("layout {name} {{ Column {{\n{}}} }}", call.repeat(calls))
}

// ---------------------------------------------------------------------------
// Each source of a long name
// ---------------------------------------------------------------------------

/// A required slot whose name is 500 KB, left unbound at 150 call sites:
/// every reported error held the whole name, 50 MB for the hundred.
#[test]
fn a_slot_name_of_any_length_is_bounded() {
    let slot = format!("s{}", "a".repeat(500_000));
    let mil = format!("component Card {{ slot {slot} : text ; }}");
    let error = resolve_err(
        &[("Card", &mil, "layout Card { Box }")],
        consumer("Demo", 150),
    );
    assert_eq!(each(&error).len(), MAX_REPORTED_ERRORS);
    assert_bounded(&error, 2_048);
    let LayoutResolveError::SlotBindingMissing { slot: kept, .. } = &each(&error)[0] else {
        panic!("{error:?}")
    };
    assert!(
        kept.starts_with("saaa") && kept.ends_with("… (500001 bytes)"),
        "{kept}"
    );
}

/// The consumer layout's own name, 500 KB, is in every error it gets.
#[test]
fn a_consumer_name_of_any_length_is_bounded() {
    let name = format!("D{}", "a".repeat(500_000));
    let error = resolve_err(
        &[(
            "Card",
            "component Card { slot title : text ; }",
            "layout Card { Box }",
        )],
        consumer(&name, 150),
    );
    assert_eq!(each(&error).len(), MAX_REPORTED_ERRORS);
    assert_bounded(&error, 2_048);
}

/// 150 call sites under 12 nested parts of 60,000 characters each: every
/// call site was a 720 KB path, and the hundred reported printed 72 MB.
/// The path keeps its last segments, ending at the call site itself.
#[test]
fn a_call_site_keeps_its_last_segments() {
    let mut open = String::new();
    let mut close = String::new();
    for level in 0..12 {
        let part = format!("p{level}{}", "a".repeat(60_000));
        open.push_str(&format!("Column [ {part} ] {{\n"));
        close.push_str("}\n");
    }
    let calls = format!("pkg::{PKG}::Card\n").repeat(150);
    let layout = format!("layout Demo {{ {open}{calls}{close}}}");
    let error = resolve_err(
        &[(
            "Card",
            "component Card { slot title : text ; }",
            "layout Card { Box }",
        )],
        layout,
    );
    assert_eq!(each(&error).len(), MAX_REPORTED_ERRORS);
    assert_bounded(&error, 2_048);
    let LayoutResolveError::SlotBindingMissing { call_site, .. } = &each(&error)[0] else {
        panic!("{error:?}")
    };
    let segments: Vec<&str> = call_site.split(" > ").collect();
    // `… 5 more`, then the last 8 of the 13 segments: 12 columns and the
    // call site.
    assert_eq!(segments.len(), MAX_CALL_SITE_SEGMENTS + 1, "{call_site}");
    assert_eq!(segments[0], "… 5 more", "{call_site}");
    assert_eq!(
        segments[MAX_CALL_SITE_SEGMENTS],
        format!("pkg::{PKG}::Card#1")
    );
    for segment in &segments[1..MAX_CALL_SITE_SEGMENTS] {
        assert!(
            segment.starts_with("Column[p") && segment.ends_with(" bytes)"),
            "{segment}"
        );
        assert!(segment.len() <= MAX_ERROR_NAME_BYTES, "{}", segment.len());
    }
}

/// A tag naming a 300 KB package. No package that long is ever found
/// (#22373), so it is not found, and the error says so briefly.
#[test]
fn a_package_name_in_a_tag_is_bounded() {
    let package = format!("p{}", "a".repeat(300_000));
    let error = resolve_err(
        &[("Card", "component Card { }", "layout Card { Box }")],
        format!("layout Demo {{ pkg::{package}::Card }}"),
    );
    assert!(
        matches!(error, LayoutResolveError::PackageNotFound { .. }),
        "{error:?}"
    );
    assert_bounded(&error, 2_048);
}

/// A tag naming a 300 KB component the package does not export.
#[test]
fn a_component_name_in_a_tag_is_bounded() {
    let component = format!("C{}", "a".repeat(300_000));
    let error = resolve_err(
        &[("Card", "component Card { }", "layout Card { Box }")],
        format!("layout Demo {{ pkg::{PKG}::{component} }}"),
    );
    assert!(
        matches!(error, LayoutResolveError::ComponentNotExported { .. }),
        "{error:?}"
    );
    assert_bounded(&error, 4_096);
}

/// A callee expression reading a free 500 KB name. Its expression was
/// already quoted at 200 characters; the name itself was not cut.
#[test]
fn an_identifier_of_any_length_is_bounded() {
    let identifier = format!("h{}", "a".repeat(500_000));
    let mll = format!("layout Card {{ If ( when: ( {identifier} > 0 ) ) {{ Box }} }}");
    let error = resolve_err(
        &[("Card", "component Card { }", &mll)],
        format!("layout Demo {{ pkg::{PKG}::Card }}"),
    );
    assert!(
        each(&error)
            .iter()
            .any(|e| matches!(e, LayoutResolveError::UndeclaredExpressionIdentifier { .. })),
        "{error:?}"
    );
    assert_bounded(&error, 2_048);
}

// ---------------------------------------------------------------------------
// Where the cut falls
// ---------------------------------------------------------------------------

/// A name of exactly 128 bytes is kept whole; one byte more keeps its
/// first 96 bytes and its length. The numbers are the spec's (UI34), not
/// the constant's, so a changed constant fails here.
#[test]
fn a_name_is_cut_only_past_the_cap() {
    assert_eq!(MAX_ERROR_NAME_BYTES, 128);
    for (length, kept) in [(128, None), (129, Some(96))] {
        let slot = format!("s{}", "a".repeat(length - 1));
        let mil = format!("component Card {{ slot {slot} : text ; }}");
        let error = resolve_err(
            &[("Card", &mil, "layout Card { Box }")],
            consumer("Demo", 1),
        );
        let LayoutResolveError::SlotBindingMissing { slot: reported, .. } = &error else {
            panic!("{error:?}")
        };
        match kept {
            None => assert_eq!(reported, &slot),
            Some(prefix) => {
                assert_eq!(*reported, format!("{}… ({length} bytes)", &slot[..prefix]));
                assert!(reported.len() <= MAX_ERROR_NAME_BYTES);
            }
        }
    }
}

/// A call site of exactly `MAX_CALL_SITE_SEGMENTS` segments is kept whole;
/// one more drops the first and says so.
#[test]
fn a_call_site_is_cut_only_past_the_cap() {
    for depth in [MAX_CALL_SITE_SEGMENTS - 1, MAX_CALL_SITE_SEGMENTS] {
        let open = (0..depth)
            .map(|level| format!("Column [ p{level} ] {{\n"))
            .collect::<String>();
        let close = "}\n".repeat(depth);
        let layout = format!("layout Demo {{ {open}pkg::{PKG}::Card\n{close}}}");
        let error = resolve_err(
            &[(
                "Card",
                "component Card { slot title : text ; }",
                "layout Card { Box }",
            )],
            layout,
        );
        let LayoutResolveError::SlotBindingMissing { call_site, .. } = &error else {
            panic!("{error:?}")
        };
        let mut whole: Vec<String> = (0..depth)
            .map(|level| format!("Column[p{level}]"))
            .collect();
        whole.push(format!("pkg::{PKG}::Card#1"));
        if whole.len() <= MAX_CALL_SITE_SEGMENTS {
            assert_eq!(*call_site, whole.join(" > "));
        } else {
            let kept = &whole[whole.len() - MAX_CALL_SITE_SEGMENTS..];
            assert_eq!(*call_site, format!("… 1 more > {}", kept.join(" > ")));
        }
    }
}

/// A call-site segment is cut by the same rule: `Column[<part>]` of exactly
/// 128 bytes is kept whole, of 129 bytes is cut.
#[test]
fn a_call_site_segment_is_cut_only_past_the_cap() {
    for (part_len, whole) in [(120, true), (121, false)] {
        let part = format!("p{}", "a".repeat(part_len - 1));
        let segment = format!("Column[{part}]");
        assert_eq!(segment.len(), part_len + 8);
        let layout = format!("layout Demo {{ Column [ {part} ] {{ pkg::{PKG}::Card }} }}");
        let error = resolve_err(
            &[(
                "Card",
                "component Card { slot title : text ; }",
                "layout Card { Box }",
            )],
            layout,
        );
        let LayoutResolveError::SlotBindingMissing { call_site, .. } = &error else {
            panic!("{error:?}")
        };
        let first = call_site.split(" > ").next().unwrap();
        if whole {
            assert_eq!(first, segment);
        } else {
            assert_eq!(first, format!("{}… (129 bytes)", &segment[..96]));
        }
    }
}
