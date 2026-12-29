//! Every binary of this crate is listed as firmware or as a host tool.
//!
//! `build.rs` gives `link.x` only to the binaries in `FIRMWARE_BINS`. One
//! missing from it links to an image with no code at all, and nothing fails:
//! `uno-r4-wifi-ejected-blink` did that. This test reads the binaries Cargo
//! will build (the `[[bin]]` entries of `Cargo.toml`, and everything under
//! `src/bin`, which Cargo builds whether or not it is declared) and names any
//! that neither list has.

#[path = "../build_support/firmware_bins.rs"]
mod firmware_bins;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use firmware_bins::{FIRMWARE_BINS, HOST_BINS};

/// The `name` and `path` of each `[[bin]]` entry of a manifest.
fn declared_bins(manifest: &str) -> Vec<(String, String)> {
    let value = |line: &str, key: &str| {
        let rest = line.strip_prefix(key)?.trim_start().strip_prefix('=')?;
        Some(rest.trim().trim_matches('"').to_string())
    };
    manifest
        .split("\n[")
        .filter(|table| table.starts_with("[bin]]"))
        .map(|table| {
            let find = |key| table.lines().find_map(|line| value(line, key));
            (
                find("name").expect("a [[bin]] has a name"),
                find("path").expect("a [[bin]] has a path"),
            )
        })
        .collect()
}

/// The binaries Cargo builds: the declared ones, and one per source under
/// `src/bin` that no entry claims, named after it.
fn built_bins(declared: &[(String, String)], sources: &[String]) -> BTreeSet<String> {
    let mut bins: BTreeSet<String> = declared.iter().map(|(name, _)| name.clone()).collect();
    for source in sources {
        if !declared.iter().any(|(_, path)| path == source) {
            let stem = source.trim_end_matches("/main.rs").trim_end_matches(".rs");
            bins.insert(stem.trim_start_matches("src/bin/").to_string());
        }
    }
    bins
}

/// The binaries on neither list, and the listed names that are no binary.
fn mismatches(built: &BTreeSet<String>, listed: &[&str]) -> (Vec<String>, Vec<String>) {
    let listed: BTreeSet<String> = listed.iter().map(|name| name.to_string()).collect();
    (
        built.difference(&listed).cloned().collect(),
        listed.difference(built).cloned().collect(),
    )
}

/// `src/bin/x.rs`, and `src/bin/x/main.rs`.
fn bin_sources(root: &Path) -> Vec<String> {
    fs::read_dir(root.join("src/bin"))
        .expect("src/bin")
        .filter_map(|entry| {
            let entry = entry.expect("a directory entry");
            let name = entry.file_name().into_string().expect("a UTF-8 name");
            if entry.path().join("main.rs").is_file() {
                Some(format!("src/bin/{name}/main.rs"))
            } else {
                name.ends_with(".rs").then(|| format!("src/bin/{name}"))
            }
        })
        .collect()
}

#[test]
fn every_binary_is_listed_as_firmware_or_as_a_host_tool() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = include_str!("../Cargo.toml").replace("\r\n", "\n");
    let built = built_bins(&declared_bins(&manifest), &bin_sources(root));
    let listed: Vec<&str> = FIRMWARE_BINS.iter().chain(&HOST_BINS).copied().collect();

    let (unlisted, unknown) = mismatches(&built, &listed);

    assert!(
        unlisted.is_empty(),
        "add to build_support/firmware_bins.rs, or the image will have no code: {unlisted:?}"
    );
    assert!(unknown.is_empty(), "listed but not a binary: {unknown:?}");
    assert_eq!(listed.len(), built.len(), "a binary is listed twice");
}

/// The check above must be able to fail: a declared binary and an undeclared
/// source that are on no list are both reported, as is a listed name that no
/// binary has.
#[test]
fn the_check_reports_unlisted_and_unknown_binaries() {
    let manifest = "[package]\nname = \"p\"\n\n[[bin]]\nname = \"new-image\"\n\
                    path = \"src/bin/new_image.rs\"\n\n[dependencies]\n";
    let sources = [
        "src/bin/new_image.rs".to_string(),
        "src/bin/undeclared.rs".to_string(),
        "src/bin/in_a_dir/main.rs".to_string(),
    ];

    let built = built_bins(&declared_bins(manifest), &sources);

    assert_eq!(
        mismatches(&built, &["gone"]),
        (
            vec![
                "in_a_dir".to_string(),
                "new-image".to_string(),
                "undeclared".to_string()
            ],
            vec!["gone".to_string()]
        )
    );
}
