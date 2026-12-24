//! The README's weakness matrix must have exactly one row for every class in
//! the registry, each closed or listed as a gap, and every test it cites must
//! exist.

const REGISTRY: &str = include_str!("../../../../specs/data/weakness-registry-v2.json");
const README: &str = include_str!("../README.md");
const SOURCES: [&str; 8] = [
    include_str!("faults.rs"),
    include_str!("fuzz.rs"),
    include_str!("modes.rs"),
    include_str!("previews.rs"),
    include_str!("roundtrip.rs"),
    include_str!("../src/lib.rs"),
    include_str!("../src/symbol.rs"),
    include_str!("weakness_matrix.rs"),
];

fn rows() -> Vec<(u32, &'static str, &'static str)> {
    README
        .lines()
        .filter_map(|line| {
            let mut cells = line.strip_prefix("| CWE-")?.split('|').map(str::trim);
            let cwe = cells.next()?.parse().ok()?;
            Some((cwe, cells.next()?, cells.next()?))
        })
        .collect()
}

#[test]
fn one_row_per_registry_class() {
    let mut registry: Vec<u32> = REGISTRY
        .lines()
        .filter_map(|l| l.trim().strip_prefix("\"cwe\": "))
        .map(|v| v.trim_end_matches(',').parse().expect("a CWE number"))
        .collect();
    assert!(registry.len() >= 29);
    registry.sort_unstable();
    let mut matrix: Vec<u32> = rows()
        .into_iter()
        .map(|(cwe, ..)| cwe)
        .filter(|cwe| registry.contains(cwe))
        .collect();
    matrix.sort_unstable();
    assert_eq!(matrix, registry);
    for (cwe, status, evidence) in rows() {
        assert!(
            ["excluded", "discharged", "gap"].contains(&status),
            "CWE-{cwe}: {status}"
        );
        assert!(evidence.len() > 12, "CWE-{cwe} has no argument");
    }
}

#[test]
fn cited_tests_exist() {
    let mut cited = 0;
    for (cwe, _, evidence) in rows() {
        for name in evidence.split('`').skip(1).step_by(2) {
            let is_test_name = name.contains('_')
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit());
            if is_test_name {
                let definition = format!("fn {name}(");
                assert!(
                    SOURCES.iter().any(|s| s.contains(&definition)),
                    "CWE-{cwe} cites missing test {name}"
                );
                cited += 1;
            }
        }
    }
    assert!(cited > 20, "{cited}");
}
