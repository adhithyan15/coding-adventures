#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b1_cross_subject {
        include!("support/b1_cross_subject.rs");
    }
    include!("generated/b1_cross_evidence.rs");

    pub fn set_test_digest(digest: &str) {
        mixed_set_source_digest_for_next_suite(digest);
    }
}

use coding_adventures_test_bootstrap::run::{Options, Outcome, Suite};
use std::path::PathBuf;
use std::process::Command;

fn run(suite: &Suite, seed: u64) -> Vec<Outcome> {
    let mut tap = Vec::new();
    let (_, outcomes) = suite
        .run_recorded(
            &Options {
                seed,
                sabotage: false,
            },
            &mut tap,
        )
        .expect("suite runs");
    outcomes
}

fn output_path(case: &str) -> PathBuf {
    let path = std::env::temp_dir()
        .canonicalize()
        .expect("canonical temp directory")
        .join(format!(
            "d005b1-provenance-{case}-{}.json",
            std::process::id()
        ));
    let _ = std::fs::remove_file(&path);
    std::env::set_var("WARRANT_EVIDENCE_OUT", &path);
    path
}

fn clear_run_environment() {
    for key in [
        "WARRANT_EVIDENCE_FAULT",
        "WARRANT_EVIDENCE_FILTER",
        "WARRANT_EVIDENCE_ATTACK",
    ] {
        std::env::remove_var(key);
    }
}

fn run_if(case: &str, body: impl FnOnce()) {
    if std::env::var("D005B1_CASE").ok().as_deref() == Some(case) {
        clear_run_environment();
        body();
    }
}

#[test]
fn publication_cases_run_in_isolated_processes() {
    const MANIFEST_FAILURE: &str = "manifest_io_failure_is_reported_after_complete_tap";
    if std::env::var("D005B1_CASE").as_deref() == Ok(MANIFEST_FAILURE) {
        return;
    }
    let exe = std::env::current_exe().expect("test executable path");
    for case in [
        "honest_shuffled_and_empty_roster",
        "faulty_then_honest_build_cannot_launder",
        "removed_filter_cannot_launder",
        "non_utf8_filter_cannot_launder",
        "writer_before_callbacks_refuses",
        "duplicate_outcome_refuses",
        "partial_outcome_refuses",
        "outcome_verdict_must_match_callback",
        "duplicate_callback_finalization_refuses",
        "second_publication_requires_fresh_process",
        "writer_guard_blocks_concurrent_build",
        "writer_before_registration_complete_refuses",
        "digest_is_owned_by_suite_ticket",
        MANIFEST_FAILURE,
    ] {
        let mut child = Command::new(&exe);
        if case == MANIFEST_FAILURE {
            // The real Warrant CLI reads this process's arguments. Invoke
            // the test binary without libtest arguments for this one case.
            child
                .env("RUST_TEST_NOCAPTURE", "1")
                .env("RUST_TEST_THREADS", "1");
        } else {
            child
                .arg("--exact")
                .arg(format!("case_{case}"))
                .arg("--nocapture");
        }
        let output = child
            .env("D005B1_CASE", case)
            .output()
            .expect("spawn isolated provenance case");
        assert!(
            output.status.success(),
            "case {case} failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if case == MANIFEST_FAILURE {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let planned: usize = stdout
                .lines()
                .find_map(|line| line.strip_prefix("1.."))
                .expect("complete TAP has a plan")
                .parse()
                .expect("TAP plan count");
            let actual = stdout
                .lines()
                .filter(|line| line.starts_with("ok ") || line.starts_with("not ok "))
                .count();
            assert!(planned > 0);
            assert_eq!(actual, planned, "full TAP is present after writer failure");
            assert_eq!(
                stderr
                    .lines()
                    .filter(|line| line.contains("cannot write evidence manifest"))
                    .collect::<Vec<_>>(),
                ["warrant: cannot write evidence manifest"]
            );
        }
    }
}


#[test]
fn case_honest_shuffled_and_empty_roster() {
    run_if("honest_shuffled_and_empty_roster", || {
        let path = output_path("honest");
        let suite = harness::build_suite(harness::Fault::None);
        let outcomes = run(&suite, 0x00D0_05B1);
        assert!(!outcomes.is_empty());
        harness::write_manifest_for(&outcomes).expect("no manifest I/O error");
        let manifest = std::fs::read_to_string(&path).expect("honest manifest");
        let identity = manifest
            .find("\"id\": \"warrant/b1_cross/example/tag_identity_honest\"")
            .expect("empty-roster example exists");
        let identity_end = manifest[identity..]
            .find("\n    }")
            .map(|offset| identity + offset)
            .expect("example row ends");
        assert!(
            manifest[identity..identity_end].contains("\"operation_observations\": []"),
            "unmonitored positive example has an explicit empty roster"
        );
        let _ = std::fs::remove_file(path);
    });
}

#[test]
fn case_faulty_then_honest_build_cannot_launder() {
    run_if("faulty_then_honest_build_cannot_launder", || {
        std::env::set_var("WARRANT_EVIDENCE_FAULT", "missing-error");
        std::env::set_var("WARRANT_EVIDENCE_FILTER", "mixed_no_calls");
        let faulty = harness::build_suite(harness::Fault::WrongCtor);
        clear_run_environment();
        let _honest_but_overlapping = harness::build_suite(harness::Fault::None);
        let outcomes = run(&faulty, 1);
        let path = output_path("faulty-launder");
        harness::write_manifest_for(&outcomes).expect("no manifest I/O error");
        assert!(!path.exists());
    });
}

#[test]
fn case_removed_filter_cannot_launder() {
    run_if("removed_filter_cannot_launder", || {
        std::env::set_var("WARRANT_EVIDENCE_FILTER", "mixed_no_calls");
        let suite = harness::build_suite(harness::Fault::None);
        std::env::remove_var("WARRANT_EVIDENCE_FILTER");
        let outcomes = run(&suite, 2);
        let path = output_path("removed-filter");
        harness::write_manifest_for(&outcomes).expect("no manifest I/O error");
        assert!(!path.exists());
    });
}

#[cfg(unix)]
#[test]
fn case_non_utf8_filter_cannot_launder() {
    run_if("non_utf8_filter_cannot_launder", || {
        use std::os::unix::ffi::OsStringExt;

        std::env::set_var(
            "WARRANT_EVIDENCE_FILTER",
            std::ffi::OsString::from_vec(vec![0xff]),
        );
        let suite = harness::build_suite(harness::Fault::None);
        std::env::remove_var("WARRANT_EVIDENCE_FILTER");
        let outcomes = run(&suite, 12);
        let path = output_path("non-utf8-filter");
        harness::write_manifest_for(&outcomes).expect("no manifest I/O error");
        assert!(!path.exists());
    });
}

#[test]
fn case_writer_before_callbacks_refuses() {
    run_if("writer_before_callbacks_refuses", || {
        let suite = harness::build_suite(harness::Fault::None);
        let path = output_path("missing-finalization");
        harness::write_manifest_for(&[]).expect("no manifest I/O error");
        assert!(!path.exists());
        drop(suite);
    });
}

#[test]
fn case_duplicate_outcome_refuses() {
    run_if("duplicate_outcome_refuses", || {
        let suite = harness::build_suite(harness::Fault::None);
        let mut outcomes = run(&suite, 3);
        outcomes.push(outcomes[0].clone());
        let path = output_path("duplicate-outcome");
        harness::write_manifest_for(&outcomes).expect("no manifest I/O error");
        assert!(!path.exists());
    });
}

#[test]
fn case_partial_outcome_refuses() {
    run_if("partial_outcome_refuses", || {
        let suite = harness::build_suite(harness::Fault::None);
        let mut outcomes = run(&suite, 4);
        outcomes.pop();
        let path = output_path("partial-outcome");
        harness::write_manifest_for(&outcomes).expect("no manifest I/O error");
        assert!(!path.exists());
    });
}

#[test]
fn case_outcome_verdict_must_match_callback() {
    run_if("outcome_verdict_must_match_callback", || {
        let suite = harness::build_suite(harness::Fault::None);
        let mut outcomes = run(&suite, 5);
        outcomes[0].verdict = coding_adventures_test_bootstrap::Verdict::fail(
            "corpus-mismatch",
            "tampered test outcome",
        );
        let path = output_path("verdict-mismatch");
        harness::write_manifest_for(&outcomes).expect("no manifest I/O error");
        assert!(!path.exists());
    });
}

#[test]
fn case_duplicate_callback_finalization_refuses() {
    run_if("duplicate_callback_finalization_refuses", || {
        let suite = harness::build_suite(harness::Fault::None);
        let _first = run(&suite, 6);
        let second = run(&suite, 7);
        let path = output_path("duplicate-callback");
        harness::write_manifest_for(&second).expect("no manifest I/O error");
        assert!(!path.exists());
    });
}

#[test]
fn case_second_publication_requires_fresh_process() {
    run_if("second_publication_requires_fresh_process", || {
        let suite = harness::build_suite(harness::Fault::None);
        let first = run(&suite, 8);
        let path = output_path("second-publication");
        harness::write_manifest_for(&first).expect("no manifest I/O error");
        assert!(path.exists());
        std::fs::remove_file(&path).expect("remove first manifest");
        let second_suite = harness::build_suite(harness::Fault::None);
        let second = run(&second_suite, 9);
        harness::write_manifest_for(&second).expect("no manifest I/O error");
        assert!(!path.exists());
    });
}

#[test]
fn case_writer_guard_blocks_concurrent_build() {
    run_if("writer_guard_blocks_concurrent_build", || {
        use std::sync::{mpsc, Arc, Barrier};

        let suite = harness::build_suite(harness::Fault::None);
        let outcomes = run(&suite, 10);
        let expected_observation_rows = outcomes
            .iter()
            .filter(|outcome| !outcome.id.contains("negctl"))
            .count();
        let path = output_path("writer-guard");
        let barrier = Arc::new(Barrier::new(2));
        harness::mixed_test_set_write_barrier(Some(Arc::clone(&barrier)));

        let writer = std::thread::spawn(move || harness::write_manifest_for(&outcomes));
        // The writer signals after it has validated and set `publishing`, while
        // still holding the publication mutex.
        barrier.wait();
        assert!(harness::mixed_test_publication_lock_busy());

        let (started_tx, started_rx) = mpsc::channel();
        let builder = std::thread::spawn(move || {
            started_tx.send(()).expect("builder start notification");
            let _foreign = harness::build_suite(harness::Fault::None);
        });
        started_rx.recv().expect("builder reached build call");
        barrier.wait();

        writer
            .join()
            .expect("manifest writer thread")
            .expect("write evidence manifest");
        builder.join().expect("foreign builder thread");
        harness::mixed_test_set_write_barrier(None);

        let manifest = std::fs::read_to_string(&path).expect("first publication is intact");
        assert_eq!(
            manifest.matches("\"operation_observations\":").count(),
            expected_observation_rows
        );
        let _ = std::fs::remove_file(path);
    });
}

#[test]
fn case_writer_before_registration_complete_refuses() {
    run_if("writer_before_registration_complete_refuses", || {
        let path = output_path("registration-incomplete");
        harness::mixed_test_begin_unfinished_registration_window();
        harness::write_manifest_for(&[]).expect("no manifest I/O error");
        assert!(!path.exists());
    });
}

#[test]
fn case_digest_is_owned_by_suite_ticket() {
    run_if("digest_is_owned_by_suite_ticket", || {
        let path = output_path("owner-digest");
        harness::set_test_digest("owner-digest-test");
        let suite = harness::build_suite(harness::Fault::None);
        let outcomes = run(&suite, 11);
        harness::write_manifest_for(&outcomes).expect("no manifest I/O error");
        let manifest = std::fs::read_to_string(&path).expect("owner digest manifest");
        assert!(manifest.contains("\"source_sha256\": \"owner-digest-test\""));
        let _ = std::fs::remove_file(path);
    });
}

#[test]
fn case_manifest_io_failure_is_reported_after_complete_tap() {
    run_if("manifest_io_failure_is_reported_after_complete_tap", || {
        let path = output_path("writer-io-failure");
        std::fs::create_dir(&path).expect("directory at the requested manifest path");
        let source = path.join("subject.rs");
        let contents = b"fn subject() {}\n";
        std::fs::write(&source, contents).expect("source framing input");
        assert_eq!(harness::run_main(&path), 1);
        assert_eq!(
            std::fs::read(&source).expect("original output remains"),
            contents
        );
        std::fs::remove_file(source).expect("remove owned source");
        std::fs::remove_dir(path).expect("remove owned directory");
    });
}
