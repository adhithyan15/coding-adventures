//! `WEAKNESS_MATRIX.md` must have exactly one row for every class in the
//! repository's registry. A class added to the registry fails this test until
//! somebody has thought about it.

const REGISTRY: &str = include_str!("../../../../specs/data/weakness-registry-v2.json");
const MATRIX: &str = include_str!("../WEAKNESS_MATRIX.md");

#[test]
fn one_closed_row_per_registry_class() {
    let classes: Vec<&str> = REGISTRY
        .split("\"cwe\":")
        .skip(1)
        .map(|rest| rest.split(',').next().unwrap().trim())
        .collect();
    assert!(classes.len() >= 29);
    for cwe in &classes {
        let start = format!("| {cwe} |");
        let rows: Vec<&str> = MATRIX.lines().filter(|l| l.starts_with(&start)).collect();
        assert_eq!(rows.len(), 1, "CWE-{cwe}");
        let status = rows[0].split('|').nth(2).unwrap().trim();
        assert!(
            ["excluded", "discharged", "gap"].contains(&status),
            "CWE-{cwe} is open: {status}"
        );
    }
    let rows = MATRIX
        .lines()
        .filter(|l| l.starts_with("| ") && l[2..].starts_with(|c: char| c.is_ascii_digit()))
        .count();
    assert_eq!(rows, classes.len());
}
