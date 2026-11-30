//! D005b1 cross-operation attribution fixture; the post-only and heap/output
//! operations share one document but each generated harness has one observer.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b1_cross_subject {
        include!("support/b1_cross_subject.rs");
    }
    include!("generated/b1_cross_evidence.rs");

    /// Install the prepared package's source digest before the mixed suite
    /// ticket is created.
    pub fn set_fixture_source_digest(digest: &str) {
        assert!(!digest.is_empty(), "the source tree has a framed digest");
        mixed_set_source_digest_for_next_suite(digest);
    }
}

#[path = "support/b1_runner.rs"]
#[allow(dead_code)]
mod runner;

use harness::Fault;
use runner::{number, object_with_string, objects_in_array, operation, run_suite};

#[test]
fn mixed_operations_report_distinct_dynamic_call_counts() {
    let run = run_suite(
        "b1_cross",
        include_str!("fixtures/b1_cross.warrant"),
        include_str!("fixtures/b1_cross.bindings"),
        include_bytes!("support/b1_cross_subject.rs"),
        harness::set_fixture_source_digest,
        || harness::build_suite(Fault::None),
        harness::write_manifest_for,
    );
    assert!(
        !run.manifest.is_empty(),
        "real writer output at {}",
        run.manifest_path.display()
    );
    let tests = objects_in_array(&run.manifest, "tests");

    let no_calls = object_with_string(&tests, "id", "warrant/b1_cross/example/mixed_no_calls");
    let no_tag = operation(no_calls, "tag");
    let no_measure = operation(no_calls, "measure");
    assert_eq!(number(no_tag, "calls_attempted"), 0, "{no_tag}");
    assert_eq!(number(no_measure, "calls_attempted"), 0, "{no_measure}");
    // Whole-run subject atomics also include generated internal negative
    // controls; the manifest intentionally omits their telemetry. Assert these
    // registered positive rows directly and use the filtered native target for
    // exact host call counts instead of subtracting guessed control calls.
    let order =
        no_calls.find("\"op\": \"tag\"").unwrap() < no_calls.find("\"op\": \"measure\"").unwrap();
    assert!(
        order,
        "observations follow source operation order: {no_calls}"
    );

    let identity = object_with_string(&tests, "id", "warrant/b1_cross/example/tag_identity_honest");
    assert!(identity.contains("\"verdict\": \"pass\""), "{identity}");
    assert!(
        identity.contains("\"operation_observations\": []"),
        "unmonitored calls keep an empty roster: {identity}"
    );

    let one_call = object_with_string(&tests, "id", "warrant/b1_cross/example/mixed_one_call");
    assert_eq!(
        number(operation(one_call, "tag"), "calls_attempted"),
        1,
        "{one_call}"
    );
    assert_eq!(
        number(operation(one_call, "measure"), "calls_attempted"),
        1,
        "{one_call}"
    );

    let repeated = object_with_string(
        &tests,
        "id",
        "warrant/b1_cross/example/mixed_repeated_calls",
    );
    assert_eq!(
        number(operation(repeated, "tag"), "calls_attempted"),
        2,
        "{repeated}"
    );
    assert_eq!(
        number(operation(repeated, "measure"), "calls_attempted"),
        2,
        "{repeated}"
    );

    let negctls: Vec<_> = tests
        .iter()
        .copied()
        .filter(|entry| entry.contains("\"kind\": \"negctl\""))
        .collect();
    assert!(!negctls.is_empty());
    assert!(negctls
        .iter()
        .all(|entry| !entry.contains("operation_observations")));
}
