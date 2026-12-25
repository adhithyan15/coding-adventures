//! D202b ordinary examples retain the origin of one actual member evaluation.

extern crate self as d202b_examples;

pub use harness::d202b_examples_subject::*;

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod d202b_examples_subject {
        include!("support/d202b_examples_subject.rs");
    }
    include!("generated/d202b_examples_evidence.rs");

    const _: fn(u8) -> MemberDetection = eval_example_echo_panics_first;

    #[cfg(test)]
    pub mod example_checks {
        use super::*;

        pub fn public_projection_and_private_origin_are_single_evaluations() {
            reset_entries();
            assert!(example_echo_panics_first(Fault::None));
            assert_eq!(d202b_examples_subject::echo_entries(), 1);

            reset_entries();
            let public_panic =
                std::panic::catch_unwind(|| example_echo_panics_first(Fault::BoolFieldFlip));
            assert!(
                public_panic.is_err(),
                "the public helper preserves its unwind"
            );
            assert_eq!(d202b_examples_subject::echo_entries(), 2);

            reset_entries();
            assert_eq!(
                neg_ex_echo_panics_first("echo", Fault::BoolFieldFlip),
                ::std::option::Option::None,
            );
            assert_eq!(
                d202b_examples_subject::echo_entries(),
                2,
                "the private negative path evaluated the conditional once",
            );
            assert_eq!(
                neg_ex_echo_always_true("echo", Fault::BoolFieldFlip),
                ::std::option::Option::Some(true)
            );
            assert_eq!(
                neg_ex_echo_detect_later("echo", Fault::BoolFieldFlip),
                ::std::option::Option::Some(false),
            );
        }

        #[test]
        fn non_bool_example_values_are_defensive_inconclusive() {
            assert_eq!(
                V::__warrant_d202_example_classify(V::Int(0)),
                ::std::option::Option::None,
            );
        }
    }
}

#[path = "support/d202a_child.rs"]
mod child;
#[path = "support/b1_runner.rs"]
#[allow(dead_code)]
mod runner;

use std::path::Path;

use child::Scratch;

const SUBJECT: &[u8] = include_bytes!("support/d202b_examples_subject.rs");
const EXPECTED_ROWS: [(&str, &str); 12] = [
    ("warrant/d202b_examples/lemma/closed_true", "pass"),
    ("warrant/d202b_examples/example/echo_panics_first", "pass"),
    ("warrant/d202b_examples/example/echo_always_true", "pass"),
    ("warrant/d202b_examples/example/echo_detect_later", "pass"),
    ("warrant/d202b_examples/example/echo_detect_after", "pass"),
    ("warrant/d202b_examples/example/bytes_panics_first", "pass"),
    ("warrant/d202b_examples/example/bytes_always_true", "pass"),
    ("warrant/d202b_examples/example/bytes_detect_later", "pass"),
    ("warrant/d202b_examples/example/bytes_detect_after", "pass"),
    (
        "warrant/d202b_examples/negctl/example/echo/bool-field-flip",
        "pass",
    ),
    (
        "warrant/d202b_examples/negctl/example/same_bytes/invert",
        "pass",
    ),
    (
        "warrant/d202b_examples/negctl/example/same_bytes/ignore-last-byte",
        "fail",
    ),
];

#[test]
fn ordinary_examples_keep_exact_origin_without_changing_public_rows() {
    const CHILD: &str = "D202B_EXAMPLES_RUN_MAIN_CHILD";
    if let Some(src) = std::env::var_os("D202A_RUN_MAIN_SRC") {
        assert!(std::env::var_os(CHILD).is_some());
        let exit = harness::run_main(Path::new(&src));
        eprintln!(
            "D202B_ECHO_INPUTS={:?};BYTE_EQUAL_ENTRIES={}",
            harness::d202b_examples_subject::echo_input_counts(),
            harness::d202b_examples_subject::equal_entries(),
        );
        std::process::exit(exit);
    }

    harness::example_checks::public_projection_and_private_origin_are_single_evaluations();

    let scratch = Scratch::new(SUBJECT);
    let executable = std::env::current_exe().expect("integration-test executable");
    let output = child::run(&executable, &scratch.src, &scratch.manifest, CHILD);
    assert_eq!(
        output.status.code(),
        Some(1),
        "one deliberate no-witness control fails"
    );
    assert!(output.elapsed <= std::time::Duration::from_secs(30));
    let tap = String::from_utf8_lossy(&output.stdout);
    let plans: Vec<_> = tap.lines().filter(|line| line.starts_with("1..")).collect();
    assert_eq!(plans, ["1..12"], "exactly one complete TAP plan: {tap}");
    let tap_points: Vec<_> = tap
        .lines()
        .filter(|line| line.starts_with("ok ") || line.starts_with("not ok "))
        .collect();
    assert_eq!(tap_points.len(), 12, "{tap}");
    for (id, _) in EXPECTED_ROWS {
        assert_eq!(
            tap_points
                .iter()
                .filter(|line| line
                    .split_once(" - ")
                    .is_some_and(|(_, actual)| actual == id))
                .count(),
            1,
            "TAP includes exactly one point for {id}: {tap}"
        );
    }
    let failed_points: Vec<_> = tap
        .lines()
        .filter(|line| line.starts_with("not ok "))
        .collect();
    assert_eq!(failed_points.len(), 1, "{tap}");
    let expected_failure_id = "warrant/d202b_examples/negctl/example/same_bytes/ignore-last-byte";
    assert_eq!(
        failed_points[0].split_once(" - ").map(|(_, id)| id),
        Some(expected_failure_id),
        "{tap}"
    );
    assert!(
        !tap.lines().any(|line| line.starts_with("Bail out!")),
        "{tap}"
    );

    let counts = String::from_utf8_lossy(&output.stderr);
    let counts = counts
        .lines()
        .find_map(|line| line.strip_prefix("D202B_ECHO_INPUTS="))
        .expect("writer child reports actual native entries");
    assert_eq!(
        counts, "[4, 3, 1, 1];BYTE_EQUAL_ENTRIES=15",
        "the scoped selector stops at its first detector and every intended native path ran"
    );

    let metadata = std::fs::symlink_metadata(&scratch.manifest).expect("writer output metadata");
    assert!(
        metadata.file_type().is_file(),
        "writer created a regular manifest"
    );
    const MAX_MANIFEST: u64 = 1024 * 1024;
    assert!(
        metadata.len() <= MAX_MANIFEST,
        "manifest respects fixture cap"
    );
    let file = std::fs::File::open(&scratch.manifest).expect("real writer output exists");
    let opened = file.metadata().expect("opened manifest metadata");
    assert!(opened.file_type().is_file(), "opened manifest is regular");
    assert!(
        opened.len() <= MAX_MANIFEST,
        "opened manifest respects fixture cap"
    );
    let mut bytes = Vec::new();
    use std::io::Read;
    file.take(MAX_MANIFEST + 1)
        .read_to_end(&mut bytes)
        .expect("read bounded manifest");
    assert!(
        bytes.len() as u64 <= MAX_MANIFEST,
        "manifest did not grow past cap"
    );
    assert_eq!(
        bytes.len() as u64,
        opened.len(),
        "manifest length stayed stable"
    );
    let manifest = String::from_utf8(bytes).expect("manifest UTF-8");
    let framed = coding_adventures_test_bootstrap::manifest::source_tree_framing(&scratch.src)
        .expect("frame exact private fixture source");
    let source_digest = coding_adventures_sha256::sha256_hex(&framed);
    assert!(manifest.contains("\"schema\": \"warrant-test-evidence-v1\""));
    assert!(manifest.contains("\"module\": \"d202b_examples\""));
    assert!(manifest.contains(&format!("\"source_sha256\": \"{source_digest}\"")));
    let tests = runner::objects_in_array(&manifest, "tests");
    assert_eq!(tests.len(), 12, "exact complete registration roster");

    for (name, verdict) in EXPECTED_ROWS {
        let row = runner::object_with_string(&tests, "id", name);
        assert!(
            row.contains(&format!("\"verdict\": \"{verdict}\"")),
            "{row}"
        );
    }

    let scoped = runner::object_with_string(
        &tests,
        "id",
        "warrant/d202b_examples/negctl/example/echo/bool-field-flip",
    );
    assert!(scoped.contains("\"verdict\": \"pass\""), "{scoped}");
    assert!(
        scoped.contains("\"caught_by\": \"echo_detect_later\""),
        "panic and true members do not block the later detector, and scoped selection stops there: {scoped}"
    );

    let collecting = runner::object_with_string(
        &tests,
        "id",
        "warrant/d202b_examples/negctl/example/same_bytes/invert",
    );
    assert!(collecting.contains("\"verdict\": \"pass\""), "{collecting}");
    assert!(
        collecting.contains("\"caught_by\": \"bytes_detect_later,bytes_detect_after\""),
        "collecting selection records only real detectors in declaration order: {collecting}"
    );

    let no_witness = runner::object_with_string(&tests, "id", expected_failure_id);
    assert!(no_witness.contains("\"verdict\": \"fail\""), "{no_witness}");
    assert!(no_witness.contains("\"caught_by\": \"\""), "{no_witness}");
}
