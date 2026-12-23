//! `adj-facts-stdlib/physics/energy-forms.adj` through the built CLI.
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
        .join("../../../specs/data/adj-facts-stdlib/physics/energy-forms.adj");
    let dir = scratch("energy-forms");
    std::fs::copy(&src, dir.join("energy-forms.adj")).expect("copy shipped library");
    let mut case = String::from("import \"energy-forms.adj\"\n");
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
            "energy_form_token(chemical, $V0)",
            &["bonds"],
            r#"Chemical energy is energy stored in the bonds between atoms in molecules."#,
            "https://www.ndstudies.gov/energy/level2/node/32",
        ),
        (
            "energy_form_token(nuclear, $V0)",
            &["nucleus"],
            r#"Nuclear energy is the stored energy of the nucleus, or center, of an atom."#,
            "https://www.ndstudies.gov/energy/level2/node/32",
        ),
        (
            "energy_form_token(gravitational, $V0)",
            &["height"],
            r#"In mechanics, we often talk about gravitational potential energy (due to height) and elastic potential energy (due to stretching or compressing)."#,
            "https://courses.ems.psu.edu/egee102/book/export/html/2324",
        ),
        (
            "energy_form_token(radiant, $V0)",
            &["electromagnetic"],
            r#"Radiant energy is the energy of electromagnetic radiation traveling in waves."#,
            "https://www.ndstudies.gov/energy/level2/node/32",
        ),
        (
            "energy_form_token(thermal, $V0)",
            &["heat"],
            r#"Thermal energy, or heat, is the internal energy in substances caused by atoms and molecules moving and colliding with each other."#,
            "https://www.ndstudies.gov/energy/level2/node/32",
        ),
        (
            "energy_form_token(motion, $V0)",
            &["moving"],
            r#"Motion energy is the movement of substances and objects from one place to another when a force is applied."#,
            "https://www.ndstudies.gov/energy/level2/node/32",
        ),
        (
            "energy_form_token(electrical, $V0)",
            &["electrons"],
            r#"Electrical energy is the movement of electrons."#,
            "https://www.ndstudies.gov/energy/level2/node/32",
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
    let out = ask(&["energy_form_token(no_such_subject, $V0)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}

#[test]
fn rows_without_a_replacement_source_are_gone() {
    for query in ["energy_form_token(mechanical, $V0)"] {
        let out = ask(&[query]);
        assert!(
            out.contains("\"abstained\":true"),
            "{query} abstains: {out}"
        );
    }
}

#[test]
fn reverse_recall_binds_exactly_the_tabled_rows() {
    let out = ask(&["energy_form_token($F, heat)"]);
    for value in ["thermal"] {
        assert!(
            out.contains(&format!("\"F\":\"{value}\"")),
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
    let out = ask(&["energy_form_token(magnetic, $T)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}
