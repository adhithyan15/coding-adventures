//! `adj-facts-stdlib/physics/energy-sources.adj` through the built CLI.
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
        .join("../../../specs/data/adj-facts-stdlib/physics/energy-sources.adj");
    let dir = scratch("energy-sources");
    std::fs::copy(&src, dir.join("energy-sources.adj")).expect("copy shipped library");
    let mut case = String::from("import \"energy-sources.adj\"\n");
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
        "\"citations\":[{{\"source\":\"{source}\",\"locator\":\"{locator}\",\"annotations\":{{\"trust\":\"authoritative\"}},\"corroborations\":[]}}]"
    )
}

#[test]
fn every_row_answers_with_its_own_citation_and_no_other() {
    let cases: &[(&str, &[&str], &str, &str)] = &[
        (
            "energy_source_class(coal, $V0)",
            &["nonrenewable"],
            r#"Most of the world still relies on nonrenewable sources like coal, oil, and natural gas, fossil fuels formed over millions of years."#,
            "https://courses.ems.psu.edu/egee102/book/export/html/2324",
        ),
        (
            "energy_source_class(natural_gas, $V0)",
            &["nonrenewable"],
            r#"Most of the world still relies on nonrenewable sources like coal, oil, and natural gas, fossil fuels formed over millions of years."#,
            "https://courses.ems.psu.edu/egee102/book/export/html/2324",
        ),
        (
            "energy_source_class(petroleum, $V0)",
            &["nonrenewable"],
            r#"Most of the world still relies on nonrenewable sources like coal, oil, and natural gas, fossil fuels formed over millions of years."#,
            "https://courses.ems.psu.edu/egee102/book/export/html/2324",
        ),
        (
            "energy_source_class(solar, $V0)",
            &["renewable"],
            r#"But cleaner, sustainable renewable sources—such as sunlight, wind, water, and geothermal heat—are rapidly growing and offer a path toward a healthier planet."#,
            "https://courses.ems.psu.edu/egee102/book/export/html/2324",
        ),
        (
            "energy_source_class(wind, $V0)",
            &["renewable"],
            r#"But cleaner, sustainable renewable sources—such as sunlight, wind, water, and geothermal heat—are rapidly growing and offer a path toward a healthier planet."#,
            "https://courses.ems.psu.edu/egee102/book/export/html/2324",
        ),
        (
            "energy_source_class(hydropower, $V0)",
            &["renewable"],
            r#"But cleaner, sustainable renewable sources—such as sunlight, wind, water, and geothermal heat—are rapidly growing and offer a path toward a healthier planet."#,
            "https://courses.ems.psu.edu/egee102/book/export/html/2324",
        ),
        (
            "energy_source_class(geothermal, $V0)",
            &["renewable"],
            r#"But cleaner, sustainable renewable sources—such as sunlight, wind, water, and geothermal heat—are rapidly growing and offer a path toward a healthier planet."#,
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
    let out = ask(&["energy_source_class(no_such_subject, $V0)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}

#[test]
fn rows_without_a_replacement_source_are_gone() {
    for query in [
        "energy_source_class(biomass, $V0)",
        "energy_source_class(nuclear, $V0)",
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
    let out = ask(&["energy_source_class($S, renewable)"]);
    for value in ["solar", "wind", "hydropower", "geothermal"] {
        assert!(
            out.contains(&format!("\"S\":\"{value}\"")),
            "binds {value}: {out}"
        );
    }
    assert_eq!(
        out.matches("\"citations\":[").count(),
        4,
        "exact answer count: {out}"
    );
}

#[test]
fn a_real_but_untabled_subject_abstains() {
    let out = ask(&["energy_source_class(magnetic, $Class)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}
