//! `adj-facts-stdlib/meteorology/precipitation-types.adj` through the built CLI.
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
        .join("../../../specs/data/adj-facts-stdlib/meteorology/precipitation-types.adj");
    let dir = scratch("precipitation-types");
    std::fs::copy(&src, dir.join("precipitation-types.adj")).expect("copy shipped library");
    let mut case = String::from("import \"precipitation-types.adj\"\n");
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
            "precip_form(rain, $V0)",
            &["drops"],
            r#"Rain: Rain made of liquid water droplets falls when temperatures in the air and at the surface are above freezing (32°F, 0°C)."#,
            "https://www.nesdis.noaa.gov/about/k-12-education/atmosphere/what-precipitation",
        ),
        (
            "precip_form(snow, $V0)",
            &["ice_crystals"],
            r#"Snowflakes are just collections of ice crystals that cling to each other as they fall toward the ground."#,
            "https://www.nssl.noaa.gov/education/svrwx101/winter/types/",
        ),
        (
            "precip_form(sleet, $V0)",
            &["frozen_raindrops"],
            r#"Sleet occurs when snowflakes only partially melt when they fall through a shallow layer of warm air. These slushy drops refreeze as they next fall through a deep layer of freezing air above the surface, and eventually reach the ground as frozen rain drops that bounce on impact."#,
            "https://www.nssl.noaa.gov/education/svrwx101/winter/types/",
        ),
        (
            "precip_form(freezing_rain, $V0)",
            &["glaze_of_ice"],
            r#"Because they are “supercooled,” they instantly refreeze upon contact with anything that is at or below 0 degrees C, creating a glaze of ice on the ground, trees, power lines, or other objects."#,
            "https://www.nssl.noaa.gov/education/svrwx101/winter/types/",
        ),
        (
            "precip_form(hail, $V0)",
            &["balls_of_ice"],
            r#"The balls of ice that fall from clouds and can even put dents in cars are known as hail."#,
            "https://www.nesdis.noaa.gov/about/k-12-education/atmosphere/what-precipitation",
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
    let out = ask(&["precip_form(no_such_subject, $V0)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}

#[test]
fn reverse_recall_binds_exactly_the_tabled_rows() {
    let out = ask(&["precip_form($P, balls_of_ice)"]);
    for value in ["hail"] {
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
    let out = ask(&["precip_form(fog, $Form)"]);
    assert!(out.contains("\"abstained\":true"), "abstains: {out}");
}
