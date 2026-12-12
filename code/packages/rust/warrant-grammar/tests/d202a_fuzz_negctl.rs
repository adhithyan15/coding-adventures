//! D202a: a fuzz negative-control candidate with no admitted inputs is not a
//! caught fault, while an admitted semantic failure remains attributable.

extern crate self as d202a_fuzz;

pub use harness::d202a_fuzz_subject::*;

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod d202a_fuzz_subject {
        include!("support/d202a_fuzz_subject.rs");
    }
    include!("generated/d202a_fuzz_evidence.rs");

    #[cfg(test)]
    mod d202b_origin_tests {
        use super::*;
        use std::sync::atomic::{AtomicUsize, Ordering};

        static MODE: AtomicUsize = AtomicUsize::new(0);
        static CALLS: AtomicUsize = AtomicUsize::new(0);

        fn admit_all(_: &[V]) -> bool {
            true
        }

        fn sequenced_evaluation(_: &[V], _: Fault) -> CaseEvaluation {
            let call = CALLS.fetch_add(1, Ordering::Relaxed);
            match (MODE.load(Ordering::Relaxed), call) {
                (0, 0) => CaseEvaluation::Refuted,
                (0, _) => CaseEvaluation::Satisfied,
                (1, 0) => CaseEvaluation::Unavailable,
                (1, _) => CaseEvaluation::Refuted,
                (2, 0) => CaseEvaluation::Refuted,
                (2, _) => CaseEvaluation::Unavailable,
                (3, 0) => CaseEvaluation::Unavailable,
                (3, _) => CaseEvaluation::Refuted,
                (4, 0) => panic!("original property evaluation panic"),
                (4, _) => CaseEvaluation::Refuted,
                _ => CaseEvaluation::Satisfied,
            }
        }

        fn reset(mode: usize) {
            CALLS.store(0, Ordering::Relaxed);
            MODE.store(mode, Ordering::Relaxed);
        }

        #[test]
        fn property_and_fuzz_keep_the_first_original_failure_origin() {
            reset(0);
            let (verdict, _, origin) = property_core(
                "d202b/property/refuted-before-satisfied-shrink",
                &[Ty::Bool],
                admit_all,
                sequenced_evaluation,
                Fault::None,
            );
            assert!(matches!(verdict, Verdict::Fail { .. }));
            assert_eq!(origin, MemberDetection::Detected);
            assert!(CALLS.load(Ordering::Relaxed) >= 2, "PBT shrink/final probes ran");

            reset(1);
            let (verdict, _, origin) = property_core(
                "d202b/property/unavailable-before-refuting-shrink",
                &[Ty::Bool],
                admit_all,
                sequenced_evaluation,
                Fault::None,
            );
            assert!(matches!(verdict, Verdict::Fail { .. }));
            assert_eq!(origin, MemberDetection::Inconclusive);
            assert!(CALLS.load(Ordering::Relaxed) >= 2, "PBT refuting probes ran");

            reset(4);
            let (verdict, _, origin) = property_core(
                "d202b/property/panic-before-refuting-shrink",
                &[Ty::Bool],
                admit_all,
                sequenced_evaluation,
                Fault::None,
            );
            assert!(matches!(verdict, Verdict::Fail { .. }));
            assert_eq!(origin, MemberDetection::Inconclusive);
            assert_eq!(CALLS.load(Ordering::Relaxed), 1, "property panic stops this member");

            for (mode, expected, label) in [
                (2, MemberDetection::Detected, "refuted-before-unavailable-probes"),
                (3, MemberDetection::Inconclusive, "unavailable-before-refuting-probes"),
                (4, MemberDetection::Inconclusive, "panic-before-refuting-probes"),
            ] {
                reset(mode);
                let (verdict, stats, origin) = fuzz_claim_core(
                    &format!("d202b/fuzz/{label}"),
                    &[Ty::Bool],
                    admit_all,
                    sequenced_evaluation,
                    Fault::None,
                    0,
                );
                assert!(matches!(verdict, Verdict::Fail { failure_id, .. } if failure_id == FID_FUZZ_CRASH));
                assert_eq!(origin, expected, "{label}");
                let calls = CALLS.load(Ordering::Relaxed) as u64;
                assert_eq!(calls, stats.admitted, "all evaluator calls were admitted");
                assert!(calls > 8, "initial seed triage plus minimizer probes ran");
                assert_eq!(stats.iterations, 0, "no mutation iterations requested");
            }
        }
    }
}

#[path = "support/d202a_child.rs"]
mod child;

#[path = "support/b1_runner.rs"]
#[allow(dead_code)]
mod runner;

use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

use child::Scratch;
use coding_adventures_test_bootstrap::Verdict;
use runner::{number, object_with_string, objects_in_array};

const SUBJECT: &[u8] = include_bytes!("support/d202a_fuzz_subject.rs");

#[test]
fn fuzz_negctl_requires_admitted_claim_execution() {
    const CHILD: &str = "D202A_RUN_MAIN_CHILD";
    if let Some(src) = std::env::var_os("D202A_RUN_MAIN_SRC") {
        assert!(std::env::var_os(CHILD).is_some());
        let exit = harness::run_main(Path::new(&src));
        eprintln!(
            "D202A_NATIVE_ENTRIES={}, {}, {}",
            harness::d202a_fuzz_subject::echo_entries(),
            harness::d202a_fuzz_subject::same_bytes_entries(),
            harness::d202a_fuzz_subject::never_entries(),
        );
        std::process::exit(exit);
    }

    // The healthy writer run below uses no fault and therefore produces a
    // passing exhaustive row. Exercise the actual faulted member separately;
    // its public result remains the existing property-counterexample verdict.
    let (faulted_echo, faulted_stats) =
        harness::exh_echo_is_identity(harness::Fault::BoolFieldFlip);
    assert!(matches!(
        &faulted_echo,
        Verdict::Fail { failure_id, .. } if *failure_id == "property-counterexample"
    ));
    assert_eq!(faulted_stats.cases, 1);

    let scratch = Scratch::new(SUBJECT);
    let executable = std::env::current_exe().expect("integration-test executable");
    let decision_started = Instant::now();
    let output = child::run(&executable, &scratch.src, &scratch.manifest, CHILD);
    assert_eq!(
        output.status.code(),
        Some(1),
        "intentional empty claims fail"
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1..27"),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(output.elapsed <= std::time::Duration::from_secs(30));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("D202A_NATIVE_ENTRIES="), "{stderr}");
    let counts = stderr
        .lines()
        .find_map(|line| line.strip_prefix("D202A_NATIVE_ENTRIES="))
        .expect("child reports actual native call counts");
    let mut counts = counts
        .split(',')
        .map(|part| part.trim().parse::<usize>().unwrap());
    assert!(
        counts.next().unwrap() > 0,
        "echo was entered by admitted fuzz input"
    );
    assert!(
        counts.next().unwrap() > 0,
        "same_bytes was entered by admitted fuzz input"
    );
    assert_eq!(
        counts.next().unwrap(),
        0,
        "zero-admission operation never entered"
    );
    assert!(counts.next().is_none());

    let metadata = std::fs::symlink_metadata(&scratch.manifest).expect("writer file metadata");
    assert!(metadata.file_type().is_file(), "manifest is a regular file");
    assert!(scratch.manifest.starts_with(&scratch.root));
    const MAX_MANIFEST: u64 = 1024 * 1024;
    assert!(
        metadata.len() <= MAX_MANIFEST,
        "manifest exceeds fixture cap"
    );
    let file = std::fs::File::open(&scratch.manifest).expect("real writer output exists");
    let opened = file.metadata().expect("opened manifest metadata");
    assert!(opened.file_type().is_file(), "opened manifest is regular");
    assert!(
        opened.len() <= MAX_MANIFEST,
        "opened manifest exceeds fixture cap"
    );
    let mut manifest_bytes = Vec::new();
    file.take(MAX_MANIFEST + 1)
        .read_to_end(&mut manifest_bytes)
        .expect("read bounded manifest");
    assert!(
        manifest_bytes.len() as u64 <= MAX_MANIFEST,
        "manifest grew past fixture cap while reading"
    );
    assert_eq!(
        manifest_bytes.len() as u64,
        opened.len(),
        "manifest length remained stable during bounded read"
    );
    let manifest = String::from_utf8(manifest_bytes).expect("manifest UTF-8");
    let framed = coding_adventures_test_bootstrap::manifest::source_tree_framing(&scratch.src)
        .expect("frame exact private source tree");
    let source_digest = coding_adventures_sha256::sha256_hex(&framed);
    assert!(manifest.contains("\"schema\": \"warrant-test-evidence-v1\""));
    assert!(manifest.contains("\"module\": \"d202a_fuzz\""));
    assert!(
        manifest.contains(&format!("\"source_sha256\": \"{source_digest}\"")),
        "writer source pin matches exact fixture bytes"
    );
    let tests = objects_in_array(&manifest, "tests");

    let zero = object_with_string(&tests, "id", "warrant/d202a_fuzz/fuzz/zero_echo");
    assert!(zero.contains("\"verdict\": \"fail\""), "{zero}");
    assert_eq!(number(zero, "admitted"), 0, "{zero}");

    let admitted_echo =
        object_with_string(&tests, "id", "warrant/d202a_fuzz/fuzz/echo_is_identity");
    assert!(
        admitted_echo.contains("\"verdict\": \"pass\""),
        "{admitted_echo}"
    );
    assert!(number(admitted_echo, "admitted") > 0, "{admitted_echo}");

    let scoped = object_with_string(
        &tests,
        "id",
        "warrant/d202a_fuzz/negctl/fuzz/echo/bool-field-flip",
    );
    assert!(scoped.contains("\"verdict\": \"pass\""), "{scoped}");
    assert!(
        scoped.contains("\"caught_by\": \"echo_is_identity\""),
        "{scoped}"
    );

    // BytesEq is an unscoped built-in adapter, so this exercises collecting
    // rather than the scoped `find` path used by the record-returning echo.
    let collecting = object_with_string(
        &tests,
        "id",
        "warrant/d202a_fuzz/negctl/fuzz/same_bytes/invert",
    );
    assert!(collecting.contains("\"verdict\": \"pass\""), "{collecting}");
    assert!(
        collecting.contains("\"caught_by\": \"same_bytes_agrees\""),
        "{collecting}"
    );

    let no_admission = object_with_string(
        &tests,
        "id",
        "warrant/d202a_fuzz/negctl/fuzz/never/bool-field-flip",
    );
    assert!(
        no_admission.contains("\"verdict\": \"fail\""),
        "{no_admission}"
    );
    assert!(
        no_admission.contains("\"caught_by\": \"\""),
        "{no_admission}"
    );

    // Ordinary property now uses the same per-evaluation typed origin. Its
    // zero-admission member cannot claim a caught fault, while the later
    // admitted member can. Keep the unfiltered property rows above distinct
    // from this faulted negctl observation.
    let property_scoped = object_with_string(
        &tests,
        "id",
        "warrant/d202a_fuzz/negctl/property/echo/bool-field-flip",
    );
    assert!(property_scoped.contains("\"verdict\": \"pass\""), "{property_scoped}");
    assert!(
        property_scoped.contains("\"caught_by\": \"echo_is_identity\""),
        "{property_scoped}"
    );

    let property_no_witness = object_with_string(
        &tests,
        "id",
        "warrant/d202a_fuzz/negctl/property/never/bool-field-flip",
    );
    assert!(
        property_no_witness.contains("\"verdict\": \"fail\""),
        "{property_no_witness}"
    );
    assert!(
        property_no_witness.contains("\"caught_by\": \"\""),
        "{property_no_witness}"
    );

    let property_zero = object_with_string(
        &tests,
        "id",
        "warrant/d202a_fuzz/property/zero_echo",
    );
    assert!(
        property_zero.contains("\"verdict\": \"fail\""),
        "{property_zero}"
    );
    assert_eq!(number(property_zero, "cases"), 0, "{property_zero}");
    assert_eq!(number(property_zero, "discarded"), 100, "{property_zero}");

    // D202b's first typed-origin slice applies to the ordinary exhaustive
    // subject profile. The earlier zero-case member is inconclusive, so the
    // same operation/fault continues to the later member that actually sees
    // a Bool(false). The no-witness control has no later detector to borrow.
    let zero_exhaustive =
        object_with_string(&tests, "id", "warrant/d202a_fuzz/exhaustive/zero_echo");
    assert!(
        zero_exhaustive.contains("\"verdict\": \"fail\""),
        "{zero_exhaustive}"
    );
    assert_eq!(number(zero_exhaustive, "cases"), 0, "{zero_exhaustive}");
    assert_eq!(number(zero_exhaustive, "discarded"), 2, "{zero_exhaustive}");

    let later_exhaustive = object_with_string(
        &tests,
        "id",
        "warrant/d202a_fuzz/exhaustive/echo_is_identity",
    );
    assert!(
        later_exhaustive.contains("\"verdict\": \"pass\""),
        "{later_exhaustive}"
    );
    assert_eq!(number(later_exhaustive, "cases"), 2, "{later_exhaustive}");

    let exhaustive_scoped = object_with_string(
        &tests,
        "id",
        "warrant/d202a_fuzz/negctl/exhaustive/echo/bool-field-flip",
    );
    assert!(
        exhaustive_scoped.contains("\"verdict\": \"pass\""),
        "{exhaustive_scoped}"
    );
    assert!(
        exhaustive_scoped.contains("\"caught_by\": \"echo_is_identity\""),
        "zero_echo has no admitted witness; later echo_is_identity owns the detection: {exhaustive_scoped}"
    );

    let exhaustive_no_witness = object_with_string(
        &tests,
        "id",
        "warrant/d202a_fuzz/negctl/exhaustive/never/bool-field-flip",
    );
    assert!(
        exhaustive_no_witness.contains("\"verdict\": \"fail\""),
        "{exhaustive_no_witness}"
    );
    assert!(
        exhaustive_no_witness.contains("\"caught_by\": \"\""),
        "the empty-admission member must not claim detection: {exhaustive_no_witness}"
    );

    for claim in ["zero_bytes", "zero_only"] {
        let zero_row =
            object_with_string(&tests, "id", &format!("warrant/d202a_fuzz/fuzz/{claim}"));
        assert_eq!(number(zero_row, "admitted"), 0, "{zero_row}");
    }
    assert!(
        decision_started.elapsed() <= Duration::from_secs(30),
        "D202a child through manifest validation exceeded total decision bound"
    );
}
