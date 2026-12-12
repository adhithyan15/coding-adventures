//! A complete unfiltered writer run must not donate an operation call from a
//! different claim case to a failed selected-operation point.

extern crate self as d202b_claim_participation;

pub use harness::d202b_claim_participation_subject::*;

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod d202b_claim_participation_subject {
        include!("support/d202b_claim_participation_subject.rs");
    }
    include!("generated/d202b_claim_participation_evidence.rs");

    const _: fn(&[u8], &[u8]) -> bool = claim_selected_ops_bool_domain_eval;
    const _: fn(&[u8], &[u8]) -> bool = claim_selected_ops_bool_domain_neg_case;
    const _: fn(&[u8], &[u8]) -> bool = claim_cross_case_right_no_donor_eval;
    const _: fn(&[u8], &[u8]) -> bool = claim_cross_case_right_no_donor_neg_case;
}

#[path = "support/d202a_child.rs"]
mod child;
#[path = "support/b1_runner.rs"]
#[allow(dead_code)]
mod runner;

use std::path::Path;

use child::Scratch;

const SUBJECT: &[u8] = include_bytes!("support/d202b_claim_participation_subject.rs");
const EXPECTED_IDS: [&str; 40] = [
    "warrant/d202b_claim_participation/example/right_detect_before_skip",
    "warrant/d202b_claim_participation/example/right_detect_after_skip",
    "warrant/d202b_claim_participation/example/left_ignore_witness",
    "warrant/d202b_claim_participation/example/right_ignore_witness",
    "warrant/d202b_claim_participation/example/replacement_without_native",
    "warrant/d202b_claim_participation/exhaustive/selected_ops_bool_domain",
    "warrant/d202b_claim_participation/property/selected_ops_bool_domain",
    "warrant/d202b_claim_participation/fuzz/selected_ops_bool_domain",
    "warrant/d202b_claim_participation/exhaustive/add_replacement_claim",
    "warrant/d202b_claim_participation/property/add_replacement_claim",
    "warrant/d202b_claim_participation/fuzz/add_replacement_claim",
    "warrant/d202b_claim_participation/exhaustive/cross_case_right_no_donor",
    "warrant/d202b_claim_participation/property/cross_case_right_no_donor",
    "warrant/d202b_claim_participation/fuzz/cross_case_right_no_donor",
    "warrant/d202b_claim_participation/exhaustive/later_right_detector",
    "warrant/d202b_claim_participation/property/later_right_detector",
    "warrant/d202b_claim_participation/fuzz/later_right_detector",
    "warrant/d202b_claim_participation/exhaustive/later_left_detector",
    "warrant/d202b_claim_participation/property/later_left_detector",
    "warrant/d202b_claim_participation/fuzz/later_left_detector",
    "warrant/d202b_claim_participation/negctl/example/add/saturate-add",
    "warrant/d202b_claim_participation/negctl/exhaustive/add/saturate-add",
    "warrant/d202b_claim_participation/negctl/property/add/saturate-add",
    "warrant/d202b_claim_participation/negctl/fuzz/add/saturate-add",
    "warrant/d202b_claim_participation/negctl/example/left/invert",
    "warrant/d202b_claim_participation/negctl/example/left/ignore-last-byte",
    "warrant/d202b_claim_participation/negctl/exhaustive/left/invert",
    "warrant/d202b_claim_participation/negctl/exhaustive/left/ignore-last-byte",
    "warrant/d202b_claim_participation/negctl/property/left/invert",
    "warrant/d202b_claim_participation/negctl/property/left/ignore-last-byte",
    "warrant/d202b_claim_participation/negctl/fuzz/left/invert",
    "warrant/d202b_claim_participation/negctl/fuzz/left/ignore-last-byte",
    "warrant/d202b_claim_participation/negctl/example/right/invert",
    "warrant/d202b_claim_participation/negctl/example/right/ignore-last-byte",
    "warrant/d202b_claim_participation/negctl/exhaustive/right/invert",
    "warrant/d202b_claim_participation/negctl/exhaustive/right/ignore-last-byte",
    "warrant/d202b_claim_participation/negctl/property/right/invert",
    "warrant/d202b_claim_participation/negctl/property/right/ignore-last-byte",
    "warrant/d202b_claim_participation/negctl/fuzz/right/invert",
    "warrant/d202b_claim_participation/negctl/fuzz/right/ignore-last-byte",
];

#[test]
fn unfiltered_writer_requires_same_case_target_participation() {
    const CHILD: &str = "D202B_CLAIM_PARTICIPATION_RUN_MAIN_CHILD";
    if let Some(src) = std::env::var_os("D202A_RUN_MAIN_SRC") {
        assert!(std::env::var_os(CHILD).is_some());
        harness::d202b_claim_participation_subject::reset();
        let exit = harness::run_main(Path::new(&src));
        eprintln!(
            "D202B_CLAIM_PARTICIPATION_COUNTS={:?}",
            harness::d202b_claim_participation_subject::counts(),
        );
        std::process::exit(exit);
    }

    let scratch = Scratch::new(SUBJECT);
    let executable = std::env::current_exe().expect("integration-test executable");
    let output = child::run(&executable, &scratch.src, &scratch.manifest, CHILD);
    assert_eq!(
        output.status.code(),
        Some(0),
        "all registered controls have witnesses"
    );
    assert!(output.elapsed <= std::time::Duration::from_secs(30));

    let tap = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        tap.lines()
            .filter(|line| line.starts_with("1.."))
            .collect::<Vec<_>>(),
        ["1..40"],
        "one complete unfiltered TAP plan: {tap}"
    );
    let tap_rows: Vec<_> = tap
        .lines()
        .filter(|line| line.starts_with("ok ") || line.starts_with("not ok "))
        .collect();
    assert_eq!(
        tap_rows.len(),
        EXPECTED_IDS.len(),
        "complete TAP result: {tap}"
    );
    let tap_ids: Vec<_> = tap_rows
        .iter()
        .map(|line| line.split_once(" - ").expect("TAP row ID").1)
        .collect();
    let tap_numbers: Vec<_> = tap_rows
        .iter()
        .map(|line| {
            line.strip_prefix("ok ")
                .or_else(|| line.strip_prefix("not ok "))
                .expect("TAP result prefix")
                .split_once(" - ")
                .expect("TAP row number separator")
                .0
                .parse::<usize>()
                .expect("numeric TAP point")
        })
        .collect();
    assert_eq!(tap_numbers, (1..=EXPECTED_IDS.len()).collect::<Vec<_>>());
    for id in EXPECTED_IDS {
        assert_eq!(
            tap_ids.iter().filter(|actual| **actual == id).count(),
            1,
            "TAP ID {id}: {tap}"
        );
    }
    assert!(
        tap_rows.iter().all(|line| line.starts_with("ok ")),
        "all fault controls need witnesses: {tap}"
    );
    assert!(
        !tap.lines().any(|line| line.starts_with("Bail out!")),
        "{tap}"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    let counts = stderr
        .lines()
        .find_map(|line| line.strip_prefix("D202B_CLAIM_PARTICIPATION_COUNTS="))
        .expect("child reports actual tagged native calls");
    assert_eq!(
        counts, "[80, 15, 47, 54, 9, 142, 47, 3, 3, 19]",
        "all decoded tags, including the per-case skip and replacement, ran as expected"
    );

    let metadata = std::fs::symlink_metadata(&scratch.manifest).expect("manifest metadata");
    assert!(metadata.file_type().is_file(), "manifest is a regular file");
    const MAX_MANIFEST: u64 = 1024 * 1024;
    assert!(metadata.len() <= MAX_MANIFEST, "manifest respects cap");
    let manifest = std::fs::read_to_string(&scratch.manifest).expect("real writer manifest");
    assert!(manifest.contains("\"schema\": \"warrant-test-evidence-v1\""));
    assert!(manifest.contains("\"module\": \"d202b_claim_participation\""));
    let tests = runner::objects_in_array(&manifest, "tests");
    assert_eq!(
        tests.len(),
        EXPECTED_IDS.len(),
        "complete exact manifest roster"
    );
    let manifest_ids: Vec<_> = tests
        .iter()
        .map(|row| {
            EXPECTED_IDS
                .iter()
                .copied()
                .find(|id| row.contains(&format!("\"id\": \"{id}\"")))
                .unwrap_or_else(|| panic!("unknown manifest row: {row}"))
        })
        .collect();
    assert_eq!(
        manifest_ids, EXPECTED_IDS,
        "manifest follows registration order"
    );
    for id in EXPECTED_IDS {
        let row = runner::object_with_string(&tests, "id", id);
        assert!(row.contains("\"verdict\": \"pass\""), "{row}");
    }

    for mode in ["exhaustive", "property", "fuzz"] {
        let add_control_id =
            format!("warrant/d202b_claim_participation/negctl/{mode}/add/saturate-add");
        let add_control = runner::object_with_string(&tests, "id", &add_control_id);
        assert!(
            add_control.contains("\"verdict\": \"pass\""),
            "{add_control}"
        );
        assert!(
            add_control.contains("\"caught_by\": \"add_replacement_claim\""),
            "claim-level scalar replacement needs same-claim target completion despite zero native calls: {add_control}"
        );

        let right_invert_id =
            format!("warrant/d202b_claim_participation/negctl/{mode}/right/invert");
        let right_invert = runner::object_with_string(&tests, "id", &right_invert_id);
        assert!(
            right_invert.contains("\"verdict\": \"pass\""),
            "{right_invert}"
        );
        assert!(
            right_invert.contains("\"caught_by\": \"later_right_detector\""),
            "only the later same-case right detector may receive credit; selected-op and cross-case donors must be absent: {right_invert}"
        );
    }
}
