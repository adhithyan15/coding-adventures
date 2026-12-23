//! `adj-facts-stdlib/physics/energy-form-family.adj` through the built CLI.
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
        .join("../../../specs/data/adj-facts-stdlib/physics/energy-form-family.adj");
    let dir = scratch("energy-form-family");
    std::fs::copy(&src, dir.join("energy-form-family.adj")).expect("copy shipped library");
    let mut case = String::from("import \"energy-form-family.adj\"\n");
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
            "energy_form_family(chemical, $V0)",
            &["potential"],
            r#"Chemical energy is a form of potential energy stored in the bonds that hold atoms together inside molecules."#,
            "https://courses.ems.psu.edu/egee102/book/export/html/2324",
        ),
        (
            "energy_form_family(mechanical, $V0)",
            &["potential"],
            r#"Elastic energy, or stored mechanical energy, is energy stored in objects because of a force being applied."#,
            "https://www.ndstudies.gov/energy/level2/node/32",
        ),
        (
            "energy_form_family(nuclear, $V0)",
            &["potential"],
            r#"Nuclear energy is the stored energy of the nucleus, or center, of an atom."#,
            "https://www.ndstudies.gov/energy/level2/node/32",
        ),
        (
            "energy_form_family(gravitational, $V0)",
            &["potential"],
            r#"Gravitational energy is stored energy associated with gravity because of position or place."#,
            "https://www.ndstudies.gov/energy/level2/node/32",
        ),
        (
            "energy_form_family(radiant, $V0)",
            &["kinetic"],
            r#"It consists of the following forms: Radiant energy is the energy of electromagnetic radiation traveling in waves."#,
            "https://www.ndstudies.gov/energy/level2/node/32",
        ),
        (
            "energy_form_family(thermal, $V0)",
            &["kinetic"],
            r#"Thermal energy, or heat, is the internal energy in substances caused by atoms and molecules moving and colliding with each other."#,
            "https://www.ndstudies.gov/energy/level2/node/32",
        ),
        (
            "energy_form_family(motion, $V0)",
            &["kinetic"],
            r#"Motion energy is the movement of substances and objects from one place to another when a force is applied."#,
            "https://www.ndstudies.gov/energy/level2/node/32",
        ),
        (
            "energy_form_family(electrical, $V0)",
            &["kinetic"],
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
    let out = ask(&["energy_form_family(no_such_subject, $V0)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}
