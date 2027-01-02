//! `adj-facts-stdlib/anatomy/tooth-types.adj` through the built CLI.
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
        .join("../../../specs/data/adj-facts-stdlib/anatomy/tooth-types.adj");
    let dir = scratch("tooth-types");
    std::fs::copy(&src, dir.join("tooth-types.adj")).expect("copy shipped library");
    let mut case = String::from("import \"tooth-types.adj\"\n");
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
            "tooth_function(incisors, $V0)",
            &["cutting"],
            r#"The function of the incisors is to incise, or cut, into foods that are too large to fit into our mouths."#,
            "https://askanexpert.asu.edu/anthropology/stories/tales-teeth",
        ),
        (
            "tooth_function(canines, $V0)",
            &["tearing"],
            r#"Generally, incisors are used to bite into the carrots, apples or celery; canines are used to tear the dried fruit, jerky, or bread, and molars are used to grind the nuts."#,
            "https://docent.calacademy.org/educators/lesson-plans/chew-bite-chomp",
        ),
        (
            "tooth_function(premolars, $V0)",
            &["grinding"],
            r#"We use our premolars and molars like mills to crush, grind, and chew most of the food we eat."#,
            "https://askanexpert.asu.edu/anthropology/stories/tales-teeth",
        ),
        (
            "tooth_function(molars, $V0)",
            &["grinding"],
            r#"We use our premolars and molars like mills to crush, grind, and chew most of the food we eat."#,
            "https://askanexpert.asu.edu/anthropology/stories/tales-teeth",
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
    let out = ask(&["tooth_function(no_such_subject, $V0)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}

#[test]
fn reverse_recall_binds_exactly_the_tabled_rows() {
    let out = ask(&["tooth_function($T, grinding)"]);
    for value in ["premolars", "molars"] {
        assert!(
            out.contains(&format!("\"T\":\"{value}\"")),
            "binds {value}: {out}"
        );
    }
    assert_eq!(
        out.matches("\"citations\":[").count(),
        2,
        "exact answer count: {out}"
    );
}

#[test]
fn a_real_but_untabled_subject_abstains() {
    let out = ask(&["tooth_function(gums, $Job)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}
