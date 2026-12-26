//! `adj-facts-stdlib/earth-science/cloud-types.adj` through the built CLI.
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
        .join("../../../specs/data/adj-facts-stdlib/earth-science/cloud-types.adj");
    let dir = scratch("cloud-types");
    std::fs::copy(&src, dir.join("cloud-types.adj")).expect("copy shipped library");
    let mut case = String::from("import \"cloud-types.adj\"\n");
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
            "cloud_altitude(cirrus, $V0)",
            &["high"],
            r#"Cirrus (Ci), cirrocumulus (Cc), and cirrostratus (Cs) are high level clouds."#,
            "https://www.noaa.gov/jetstream/clouds/ten-basic-clouds",
        ),
        (
            "cloud_altitude(cirrostratus, $V0)",
            &["high"],
            r#"Cirrus (Ci), cirrocumulus (Cc), and cirrostratus (Cs) are high level clouds."#,
            "https://www.noaa.gov/jetstream/clouds/ten-basic-clouds",
        ),
        (
            "cloud_altitude(cirrocumulus, $V0)",
            &["high"],
            r#"Cirrus (Ci), cirrocumulus (Cc), and cirrostratus (Cs) are high level clouds."#,
            "https://www.noaa.gov/jetstream/clouds/ten-basic-clouds",
        ),
        (
            "cloud_altitude(altostratus, $V0)",
            &["middle"],
            r#"Altocumulus (Ac), altostratus (As), and nimbostratus (Ns) are mid-level clouds composed primarily of water droplets."#,
            "https://www.noaa.gov/jetstream/clouds/ten-basic-clouds",
        ),
        (
            "cloud_altitude(altocumulus, $V0)",
            &["middle"],
            r#"Altocumulus (Ac), altostratus (As), and nimbostratus (Ns) are mid-level clouds composed primarily of water droplets."#,
            "https://www.noaa.gov/jetstream/clouds/ten-basic-clouds",
        ),
        (
            "cloud_altitude(stratus, $V0)",
            &["low"],
            r#"Cumulus (Cu), stratocumulus (Sc), stratus (St), and cumulonimbus (Cb) are low clouds composed of water droplets."#,
            "https://www.noaa.gov/jetstream/clouds/ten-basic-clouds",
        ),
        (
            "cloud_altitude(cumulus, $V0)",
            &["low"],
            r#"Cumulus (Cu), stratocumulus (Sc), stratus (St), and cumulonimbus (Cb) are low clouds composed of water droplets."#,
            "https://www.noaa.gov/jetstream/clouds/ten-basic-clouds",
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
    let out = ask(&["cloud_altitude(no_such_subject, $V0)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}

#[test]
fn reverse_recall_binds_exactly_the_tabled_rows() {
    let out = ask(&["cloud_altitude($C, high)"]);
    for value in ["cirrus", "cirrostratus", "cirrocumulus"] {
        assert!(
            out.contains(&format!("\"C\":\"{value}\"")),
            "binds {value}: {out}"
        );
    }
    assert_eq!(
        out.matches("\"citations\":[").count(),
        3,
        "exact answer count: {out}"
    );
}

#[test]
fn a_real_but_untabled_subject_abstains() {
    let out = ask(&["cloud_altitude(fog, $Level)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}
