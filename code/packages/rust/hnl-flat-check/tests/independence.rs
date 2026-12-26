//! The check is only independent of the converter if it does not call it.  This test reads the
//! crate's own sources and fails when a line of code (not a comment) names either flattener, or
//! the feature that holds them.  It is a guard against a well-meant shortcut, not a proof.

use std::fs;
use std::path::Path;

const FORBIDDEN: [&str; 5] = [
    ".flatten(",
    "flatten_module",
    "from_netlist",
    "to_netlist",
    "feature = \"hnl\"",
];

fn code_lines(path: &Path) -> Vec<(usize, String)> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim_start().starts_with("//"))
        .map(|(i, l)| (i + 1, l.to_string()))
        .collect()
}

#[test]
fn no_source_line_calls_a_flattener() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = 0;
    for entry in fs::read_dir(&src).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "rs") {
            files += 1;
            for (n, line) in code_lines(&path) {
                for word in FORBIDDEN {
                    assert!(
                        !line.contains(word),
                        "{}:{n} names `{word}`: the check must not use the converter it checks",
                        path.display()
                    );
                }
            }
        }
    }
    assert!(files >= 5, "the scan must have read the sources");
}

#[test]
fn the_manifest_does_not_enable_the_converter_feature() {
    let manifest =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    // In [dependencies] (before [dev-dependencies]) hnl-flat has no `features`.
    let runtime = manifest.split("[dev-dependencies]").next().unwrap();
    let line = runtime
        .lines()
        .find(|l| l.starts_with("hnl-flat = "))
        .unwrap();
    assert!(!line.contains("features"), "{line}");
}
