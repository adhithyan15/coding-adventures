//! Malformed pages that each take a different path through tree recovery.
//!
//! The cases in `fixtures/tree-recovery-paths.dat` use the html5lib
//! tree-construction format: the source, the diagnostics it must raise, and the
//! tree it must build. They were found by a coverage-guided search for inputs
//! that reach recovery code no other test reaches, then shortened.
//!
//! The expected trees record what this parser does **today**. They are not all
//! checked against the standard, so a change that moves one is not necessarily
//! wrong: compare both trees with the standard before deciding.

mod common;

use common::{
    actual_diagnostic_codes_for_tree_case, actual_dom_dump_for_tree_case,
    parse_tree_construction_cases,
};

const CASES: &str = include_str!("fixtures/tree-recovery-paths.dat");

#[test]
fn each_recovery_path_keeps_its_tree_and_diagnostics() {
    let cases = parse_tree_construction_cases(CASES);
    assert!(cases.len() >= 200, "the fixture was read in full");
    let mut failed = Vec::new();
    for case in &cases {
        let codes = actual_diagnostic_codes_for_tree_case(case).expect("parses");
        let tree = actual_dom_dump_for_tree_case(case).expect("parses");
        if codes != case.expected_errors || tree != case.document {
            failed.push(format!(
                "{}: {:?}\n  codes {codes:?}\n  tree\n{}",
                case.source,
                case.data,
                tree.join("\n")
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n\n"));
}
