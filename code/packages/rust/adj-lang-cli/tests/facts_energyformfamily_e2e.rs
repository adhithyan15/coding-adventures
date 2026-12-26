//! `adj-facts-stdlib/physics/energy-form-family.adj` through the built CLI.
//!
//! Every row is asked on its own and its whole citation object is pinned: the
//! two-family envelope as `source`, then exactly two corroborations (the
//! sentence opening the family's list and the form's definition), closed by
//! `]`, so neither a changed span nor an added `cites` can pass unnoticed.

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

/// The whole citation object: the two-family envelope as `source`, then the
/// row's two corroborations and nothing else.
fn citation(cites: &[(&str, &str); 2]) -> String {
    let [(a, al), (b, bl)] = cites;
    format!(
        "\"citations\":[{{\"source\":\"Energy is found in different forms, but all energy falls into the following two categories – potential energy and kinetic energy.\",\"locator\":\"https://www.ndstudies.gov/energy/level2/node/32\",\"annotations\":{{\"trust\":\"authoritative\"}},\"corroborations\":[{{\"source\":\"{a}\",\"locator\":\"{al}\"}},{{\"source\":\"{b}\",\"locator\":\"{bl}\"}}]}}]"
    )
}

/// One tabled row and the evidence it must carry: the form (`chemical`), the
/// family it belongs to (`potential`), and its two corroborations as
/// `(sentence, URL)` pairs, first the one opening the family's list, then the
/// form's definition.
type FormCase = (
    &'static str,
    &'static str,
    [(&'static str, &'static str); 2],
);

#[test]
fn every_row_cites_its_family_list_and_its_definition() {
    let cases: &[FormCase] = &[
        (
            "chemical",
            "potential",
            [
                (
                    r#"Potential energy is stored energy, or the energy of position. It consists of the following forms:"#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
                (
                    r#"Chemical energy is energy stored in the bonds between atoms in molecules."#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
            ],
        ),
        (
            "mechanical",
            "potential",
            [
                (
                    r#"Potential energy is stored energy, or the energy of position. It consists of the following forms:"#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
                (
                    r#"Elastic energy, or stored mechanical energy, is energy stored in objects because of a force being applied."#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
            ],
        ),
        (
            "nuclear",
            "potential",
            [
                (
                    r#"Potential energy is stored energy, or the energy of position. It consists of the following forms:"#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
                (
                    r#"Nuclear energy is the stored energy of the nucleus, or center, of an atom."#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
            ],
        ),
        (
            "gravitational",
            "potential",
            [
                (
                    r#"Potential energy is stored energy, or the energy of position. It consists of the following forms:"#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
                (
                    r#"Gravitational energy is stored energy associated with gravity because of position or place."#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
            ],
        ),
        (
            "radiant",
            "kinetic",
            [
                (
                    r#"Kinetic energy is the energy of motion. It consists of the following forms:"#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
                (
                    r#"Radiant energy is the energy of electromagnetic radiation traveling in waves."#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
            ],
        ),
        (
            "thermal",
            "kinetic",
            [
                (
                    r#"Kinetic energy is the energy of motion. It consists of the following forms:"#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
                (
                    r#"Thermal energy, or heat, is the internal energy in substances caused by atoms and molecules moving and colliding with each other."#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
            ],
        ),
        (
            "motion",
            "kinetic",
            [
                (
                    r#"Kinetic energy is the energy of motion. It consists of the following forms:"#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
                (
                    r#"Motion energy is the movement of substances and objects from one place to another when a force is applied."#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
            ],
        ),
        (
            "electrical",
            "kinetic",
            [
                (
                    r#"Kinetic energy is the energy of motion. It consists of the following forms:"#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
                (
                    r#"Electrical energy is the movement of electrons."#,
                    "https://www.ndstudies.gov/energy/level2/node/32",
                ),
            ],
        ),
    ];
    for (form, family, cites) in cases {
        let query = format!("energy_form_family({form}, $F)");
        let out = ask(&[&query]);
        assert!(
            out.contains(&format!("\"F\":\"{family}\"")),
            "{form} -> {family}: {out}"
        );
        assert_eq!(
            out.matches("\"citations\":[").count(),
            1,
            "one answer: {out}"
        );
        assert!(out.contains(&citation(cites)), "{form} citation: {out}");
    }
}

#[test]
fn reverse_recall_binds_exactly_the_tabled_rows() {
    let out = ask(&["energy_form_family($F, kinetic)"]);
    for value in ["radiant", "thermal", "motion", "electrical"] {
        assert!(
            out.contains(&format!("\"F\":\"{value}\"")),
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
    let out = ask(&["energy_form_family(sound, $F)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}
