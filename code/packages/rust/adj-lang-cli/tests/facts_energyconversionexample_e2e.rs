//! `adj-facts-stdlib/physics/energy-conversion-example.adj` through the built CLI.
//!
//! Every row is asked on its own and its whole citation object is pinned:
//! source, locator, trust and an empty corroboration list, closed by `]`, so
//! neither a changed span nor an added `cites` can pass unnoticed. Rows that
//! lost their source (issue #15199) must abstain.

#[path = "common/scratch.rs"]
mod scratch;
use scratch::scratch;

use std::path::PathBuf;
use std::process::Command;

/// Import the shipped library and run `queries`, one per line.
fn ask(queries: &[&str]) -> String {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../specs/data/adj-facts-stdlib/physics/energy-conversion-example.adj");
    let dir = scratch("energy-conversion-example");
    std::fs::copy(&src, dir.join("energy-conversion-example.adj")).expect("copy shipped library");
    let mut case = String::from("import \"energy-conversion-example.adj\"\n");
    for q in queries {
        case.push_str(&format!("? {q}\n"));
    }
    std::fs::write(dir.join("case.adj"), case).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(dir.join("case.adj"))
        .output()
        .expect("run adj-lang-cli");
    assert!(out.status.success(), "cli should succeed for {queries:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// The citation object exactly as serialised. JSON escapes `\` and `"`.
fn only_citation(source: &str, locator: &str) -> String {
    let source = source.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "\"citations\":[{{\"source\":\"{source}\",\"locator\":\"{locator}\",\"trust\":\"authoritative\",\"corroborations\":[]}}]"
    )
}

#[test]
fn every_row_answers_with_its_own_citation_and_no_other() {
    let cases: &[(&str, &[&str], &str, &str)] = &[
        (
            "energy_conversion_example(car_engine_burning_gasoline, $V0, $V1)",
            &["chemical", "mechanical"],
            r#"A car engine turns the chemical energy in gasoline into thermal energy through combustion, then into mechanical energy to move the wheels—though much is lost as waste heat."#,
            "https://courses.ems.psu.edu/egee102/book/export/html/2324",
        ),
        (
            "energy_conversion_example(solar_photovoltaic_cell, $V0, $V1)",
            &["radiant", "electrical"],
            r#"Solar panels capture radiant energy from the Sun and convert it directly into electrical energy to power homes."#,
            "https://courses.ems.psu.edu/egee102/book/export/html/2324",
        ),
    ];
    for (query, values, source, locator) in cases {
        let out = ask(&[query]);
        for (i, value) in values.iter().enumerate() {
            assert!(
                out.contains(&format!("\"V{i}\":\"{value}\"")),
                "{query} binds {value}: {out}"
            );
        }
        assert_eq!(
            out.matches("\"citations\":[").count(),
            1,
            "one answer for {query}: {out}"
        );
        assert!(
            out.contains(&only_citation(source, locator)),
            "{query} cites {source:?}: {out}"
        );
    }
}

#[test]
fn an_unknown_subject_abstains() {
    let out = ask(&["energy_conversion_example(no_such_subject, $V0, $V1)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}

#[test]
fn rows_without_a_replacement_source_are_gone() {
    for query in [
        "energy_conversion_example(wood_burning_in_fireplace, $V0, $V1)",
        "energy_conversion_example(bicycle_going_downhill, $V0, $V1)",
    ] {
        let out = ask(&[query]);
        assert!(
            out.contains("\"abstained\":true"),
            "{query} abstains: {out}"
        );
    }
}

#[test]
fn reverse_recall_binds_exactly_the_tabled_rows() {
    let out = ask(&["energy_conversion_example($P, chemical, $Out)"]);
    for value in ["car_engine_burning_gasoline"] {
        assert!(
            out.contains(&format!("\"P\":\"{value}\"")),
            "binds {value}: {out}"
        );
    }
    assert_eq!(
        out.matches("\"citations\":[").count(),
        1,
        "exact answer count: {out}"
    );
}

#[test]
fn a_real_but_untabled_subject_abstains() {
    let out = ask(&["energy_conversion_example(toaster, $In, $Out)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}
