//! LANG110 SM20 and SM05: the machine depends on nothing it could share a bug
//! with, and contains no `unsafe`.

#[test]
fn the_machine_has_no_dependencies() {
    let manifest = include_str!("../Cargo.toml");
    // Every dependency section but the test-only one must be empty.
    let mut section = "";
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
        } else if section.contains("dependencies") && section != "[dev-dependencies]" {
            assert!(line.is_empty() || line.starts_with('#'), "a dependency in {section}: {line}");
        }
    }
    assert!(manifest.contains("\n[dependencies]\n"));
    assert!(include_str!("../src/lib.rs").contains("#![forbid(unsafe_code)]"));
}
