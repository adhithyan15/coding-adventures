//! LANG110 SM20 and SM05: the machine depends on nothing it could share a bug
//! with, and contains no `unsafe`.

/// The names a manifest section depends on.
fn names<'a>(manifest: &'a str, wanted: &str) -> Vec<&'a str> {
    let mut section = "";
    let mut found = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
        } else if section == wanted && !line.is_empty() && !line.starts_with('#') {
            found.push(line.split([' ', '=']).next().unwrap_or(line));
        }
    }
    found
}

/// The committed allowlist (SM20): what only the tests link, with everything
/// those crates depend on in turn.
#[test]
fn the_test_only_dependencies_are_the_listed_ones() {
    assert_eq!(
        names(include_str!("../Cargo.toml"), "[dev-dependencies]"),
        ["coding_adventures_sha256", "coding_adventures_test_bootstrap"]
    );
    assert_eq!(names(include_str!("../../sha256/Cargo.toml"), "[dependencies]"), ["coding_adventures_zeroize"]);
    for leaf in [include_str!("../../zeroize/Cargo.toml"), include_str!("../../test-bootstrap/Cargo.toml")] {
        assert_eq!(names(leaf, "[dependencies]"), [""; 0]);
    }
}

#[test]
fn the_machine_ships_with_no_dependencies() {
    let manifest = include_str!("../Cargo.toml");
    let mut section = "";
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
            assert!(!line.starts_with("[target"), "a target section: {line}");
        } else if section.contains("dependencies") && section != "[dev-dependencies]" {
            assert!(line.is_empty() || line.starts_with('#'), "a dependency in {section}: {line}");
        }
    }
    assert!(manifest.contains("\n[dependencies]\n"));
    assert!(include_str!("../src/lib.rs").contains("#![forbid(unsafe_code)]"));
}
