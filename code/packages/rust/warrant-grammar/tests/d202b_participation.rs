//! A real writer run checks example membership against per-member native calls.

extern crate self as d202b_participation;

pub use harness::d202b_participation_subject::*;

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod d202b_participation_subject {
        include!("support/d202b_participation_subject.rs");
    }

    include!("generated/d202b_participation_evidence.rs");
}

#[path = "support/d202a_child.rs"]
mod child;
#[path = "support/b1_runner.rs"]
#[allow(dead_code)]
mod runner;

use std::path::Path;

use child::Scratch;

const SUBJECT: &[u8] = include_bytes!("support/d202b_participation_subject.rs");
const EXPECTED_TAP_IDS: [&str; 13] = [
    "warrant/d202b_participation/example/replacement_without_native",
    "warrant/d202b_participation/negctl/example/right/ignore-last-byte",
    "warrant/d202b_participation/example/right_detect_ignore_last_byte",
    "warrant/d202b_participation/example/right_detect_before_skip",
    "warrant/d202b_participation/negctl/example/add/saturate-add",
    "warrant/d202b_participation/lemma/closed_true",
    "warrant/d202b_participation/negctl/example/left/invert",
    "warrant/d202b_participation/example/left_detect_later",
    "warrant/d202b_participation/negctl/example/right/invert",
    "warrant/d202b_participation/example/right_detect_after_skip",
    "warrant/d202b_participation/example/left_detect_ignore_last_byte",
    "warrant/d202b_participation/example/combined_left_then_right",
    "warrant/d202b_participation/negctl/example/left/ignore-last-byte",
];
const EXPECTED_ROWS: [(&str, &str); 13] = [
    (
        "warrant/d202b_participation/example/right_detect_before_skip",
        "pass",
    ),
    (
        "warrant/d202b_participation/example/combined_left_then_right",
        "pass",
    ),
    (
        "warrant/d202b_participation/example/left_detect_later",
        "pass",
    ),
    (
        "warrant/d202b_participation/example/right_detect_after_skip",
        "pass",
    ),
    (
        "warrant/d202b_participation/example/left_detect_ignore_last_byte",
        "pass",
    ),
    (
        "warrant/d202b_participation/example/right_detect_ignore_last_byte",
        "pass",
    ),
    (
        "warrant/d202b_participation/example/replacement_without_native",
        "pass",
    ),
    ("warrant/d202b_participation/lemma/closed_true", "pass"),
    (
        "warrant/d202b_participation/negctl/example/add/saturate-add",
        "pass",
    ),
    (
        "warrant/d202b_participation/negctl/example/left/invert",
        "pass",
    ),
    (
        "warrant/d202b_participation/negctl/example/left/ignore-last-byte",
        "pass",
    ),
    (
        "warrant/d202b_participation/negctl/example/right/invert",
        "pass",
    ),
    (
        "warrant/d202b_participation/negctl/example/right/ignore-last-byte",
        "pass",
    ),
];

#[test]
fn unfiltered_writer_credits_only_members_that_called_the_target() {
    const CHILD: &str = "D202B_PARTICIPATION_RUN_MAIN_CHILD";
    if let Some(src) = std::env::var_os("D202A_RUN_MAIN_SRC") {
        assert!(std::env::var_os(CHILD).is_some());
        harness::d202b_participation_subject::reset();
        let exit = harness::run_main(Path::new(&src));
        eprintln!(
            "D202B_PARTICIPATION_COUNTS={:?}",
            harness::d202b_participation_subject::counts(),
        );
        std::process::exit(exit);
    }

    let scratch = Scratch::new(SUBJECT);
    let executable = std::env::current_exe().expect("integration-test executable");
    let output = child::run(&executable, &scratch.src, &scratch.manifest, CHILD);

    assert_eq!(
        output.status.code(),
        Some(0),
        "all real controls have witnesses"
    );
    assert!(output.elapsed <= std::time::Duration::from_secs(30));
    let tap = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        tap.lines()
            .filter(|line| line.starts_with("1.."))
            .collect::<Vec<_>>(),
        ["1..13"],
        "one complete unfiltered TAP plan: {tap}"
    );
    let tap_rows: Vec<_> = tap
        .lines()
        .filter(|line| line.starts_with("ok ") || line.starts_with("not ok "))
        .collect();
    assert_eq!(tap_rows.len(), EXPECTED_ROWS.len(), "{tap}");
    let expected_ids: Vec<_> = EXPECTED_ROWS.iter().map(|(id, _)| *id).collect();
    let tap_ids: Vec<_> = tap_rows
        .iter()
        .map(|line| line.split_once(" - ").expect("TAP row ID").1)
        .collect();
    assert_eq!(
        tap_ids, EXPECTED_TAP_IDS,
        "TAP order matches the fixed seed-0 shuffle"
    );
    for (id, _) in EXPECTED_ROWS {
        assert_eq!(
            tap_rows
                .iter()
                .filter(|line| line.split_once(" - ").is_some_and(|(_, name)| name == id))
                .count(),
            1,
            "TAP contains exactly one row for {id}: {tap}"
        );
    }
    let failed: Vec<_> = tap_rows
        .iter()
        .filter(|line| line.starts_with("not ok "))
        .collect();
    assert!(
        failed.is_empty(),
        "all negative controls have a real witness: {tap}"
    );
    assert!(
        !tap.lines().any(|line| line.starts_with("Bail out!")),
        "{tap}"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    let counts = stderr
        .lines()
        .find_map(|line| line.strip_prefix("D202B_PARTICIPATION_COUNTS="))
        .expect("child reports actual native calls by input tag");
    assert_eq!(
        counts, "[5, 3, 3, 3, 3, 3, 3, 1]",
        "distinct tagged inputs show that right(00,00) was not called by the skipped member"
    );

    let metadata =
        std::fs::symlink_metadata(&scratch.manifest).expect("generated manifest metadata");
    assert!(metadata.file_type().is_file(), "manifest is a regular file");
    const MAX_MANIFEST: u64 = 1024 * 1024;
    assert!(metadata.len() <= MAX_MANIFEST, "manifest respects the cap");
    let manifest = std::fs::read_to_string(&scratch.manifest)
        .expect("real generated run_main wrote the complete manifest");
    assert!(manifest.contains("\"schema\": \"warrant-test-evidence-v1\""));
    assert!(manifest.contains("\"module\": \"d202b_participation\""));
    let tests = runner::objects_in_array(&manifest, "tests");
    assert_eq!(tests.len(), EXPECTED_ROWS.len(), "complete exact roster");
    let manifest_ids: Vec<_> = tests
        .iter()
        .map(|row| {
            EXPECTED_ROWS
                .iter()
                .find_map(|(id, _)| row.contains(&format!("\"id\": \"{id}\"")).then_some(*id))
                .unwrap_or_else(|| panic!("manifest row has unknown ID: {row}"))
        })
        .collect();
    assert_eq!(
        manifest_ids, expected_ids,
        "manifest row order matches registration order"
    );
    for (id, verdict) in EXPECTED_ROWS {
        let row = runner::object_with_string(&tests, "id", id);
        assert!(
            row.contains(&format!("\"verdict\": \"{verdict}\"")),
            "{row}"
        );
    }

    let scoped = runner::object_with_string(
        &tests,
        "id",
        "warrant/d202b_participation/negctl/example/add/saturate-add",
    );
    assert!(scoped.contains("\"verdict\": \"pass\""), "{scoped}");
    assert!(
        scoped.contains("\"caught_by\": \"replacement_without_native\""),
        "the scoped scalar replacement control retains its real witness: {scoped}"
    );

    let right_invert = runner::object_with_string(
        &tests,
        "id",
        "warrant/d202b_participation/negctl/example/right/invert",
    );
    assert!(
        right_invert.contains("\"verdict\": \"pass\""),
        "{right_invert}"
    );
    assert!(
        right_invert.contains("\"caught_by\": \"right_detect_before_skip,right_detect_after_skip,right_detect_ignore_last_byte\""),
        "the combined member returns false before its right call; only the actual right detectors count: {right_invert}"
    );
}
