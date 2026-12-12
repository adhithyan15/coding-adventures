//! Compiled D005b1 tuple observer fixture. This target contains one generated
//! observer harness and one global allocator.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b1_tuple_subject {
        include!("support/b1_tuple_subject.rs");
    }
    include!("generated/b1_tuple_evidence.rs");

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

fn with_panic_hook<R>(hook: fn(&std::panic::PanicHookInfo<'_>), body: impl FnOnce() -> R) -> R {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(hook));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body));
    std::panic::set_hook(previous);
    match result {
        Ok(value) => value,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

fn production_panic_hook(_: &std::panic::PanicHookInfo<'_>) {}

fn assert_recoverable_panic_row(entry: &str) {
    let observation = operation(entry, "explode");
    let attempted = number(observation, "calls_attempted");
    assert!(
        attempted > 0,
        "panic row has a nonzero dynamic call count: {observation}"
    );
    assert_eq!(number(observation, "calls_completed"), 0, "{observation}");
    assert_eq!(
        number(observation, "host_unreachable"),
        0,
        "panic is not typed host-unreachable"
    );
    assert_eq!(
        number(observation, "worker_entered"),
        attempted,
        "{observation}"
    );
    assert_eq!(
        number(observation, "heap_measurements"),
        attempted,
        "recoverable panics finalize real windows"
    );
    assert_eq!(
        number(observation, "heap_bound_checks"),
        attempted,
        "{observation}"
    );
}

#[test]
fn tuple_heap_post_and_unreachable_observations_are_concrete() {
    let run = with_panic_hook(production_panic_hook, || {
        run_suite(
            "b1_tuple",
            include_str!("fixtures/b1_tuple.warrant"),
            include_str!("fixtures/b1_tuple.bindings"),
            include_bytes!("support/b1_tuple_subject.rs"),
            harness::set_fixture_source_digest,
            || harness::build_suite(Fault::None),
            harness::write_manifest_for,
        )
    });
    assert!(
        !run.manifest.is_empty(),
        "real writer output at {}",
        run.manifest_path.display()
    );
    let tests = objects_in_array(&run.manifest, "tests");

    let honest = object_with_string(&tests, "id", "warrant/b1_tuple/example/step_honest");
    assert!(honest.contains("\"verdict\": \"pass\""), "{honest}");
    let step = operation(honest, "step");
    assert_eq!(number(step, "calls_attempted"), 1, "{step}");
    assert_eq!(number(step, "calls_completed"), 1, "{step}");
    assert_eq!(number(step, "worker_entered"), 1, "{step}");
    assert_eq!(number(step, "heap_measurements"), 1, "{step}");
    assert_eq!(number(step, "heap_bound_checks"), 1, "{step}");
    assert_eq!(number(step, "heap_bound_violations"), 0, "{step}");
    assert_eq!(
        number(step, "max_peak"),
        0,
        "a measured zero differs from no entry"
    );
    assert_eq!(
        number(step, "post_outside_refinement"),
        0,
        "ordinary calls must be admitted"
    );
    assert_eq!(
        number(step, "post_refinement_unavailable"),
        0,
        "ordinary refinement must be evaluable"
    );
    let post_rows = objects_in_array(step, "post_rows");
    assert_eq!(post_rows.len(), 2, "{step}");
    assert_eq!(number(post_rows[0], "satisfied"), 1, "{step}");
    assert_eq!(number(post_rows[0], "not_reached"), 0, "{step}");
    assert_eq!(number(post_rows[1], "satisfied"), 1, "{step}");

    let heap_only = object_with_string(&tests, "id", "warrant/b1_tuple/example/step_heap_only");
    assert!(heap_only.contains("\"verdict\": \"fail\""), "{heap_only}");
    let heap = operation(heap_only, "step");
    assert_eq!(number(heap, "heap_bound_violations"), 1, "{heap}");
    assert_eq!(
        number(objects_in_array(heap, "post_rows")[0], "satisfied"),
        1,
        "{heap}"
    );

    let post_only = object_with_string(&tests, "id", "warrant/b1_tuple/example/step_post_only");
    assert!(post_only.contains("\"verdict\": \"fail\""), "{post_only}");
    let post = operation(post_only, "step");
    let rows = objects_in_array(post, "post_rows");
    assert_eq!(number(rows[0], "violated"), 1, "{post}");
    assert_eq!(
        number(rows[1], "not_reached"),
        1,
        "a false row short-circuits later rows"
    );

    let both = object_with_string(&tests, "id", "warrant/b1_tuple/example/step_heap_and_post");
    assert!(both.contains("\"verdict\": \"fail\""), "{both}");
    let both = operation(both, "step");
    assert_eq!(number(both, "heap_bound_violations"), 1, "{both}");
    assert_eq!(
        number(objects_in_array(both, "post_rows")[0], "violated"),
        1,
        "{both}"
    );

    let outside = object_with_string(
        &tests,
        "id",
        "warrant/b1_tuple/example/step_input_refinement_false",
    );
    let outside_op = operation(outside, "step");
    assert_eq!(
        number(outside_op, "post_outside_refinement"),
        1,
        "{outside_op}"
    );
    assert_eq!(
        number(objects_in_array(outside_op, "post_rows")[0], "not_reached"),
        0,
        "refinement rejection precedes post-row evaluation: {outside_op}"
    );

    let unavailable = object_with_string(
        &tests,
        "id",
        "warrant/b1_tuple/example/step_input_refinement_unevaluable",
    );
    let unavailable_op = operation(unavailable, "step");
    assert_eq!(
        number(unavailable_op, "post_refinement_unavailable"),
        1,
        "{unavailable_op}"
    );
    assert_eq!(
        number(unavailable_op, "post_outside_refinement"),
        0,
        "{unavailable_op}"
    );
    assert!(
        unavailable.contains("\"verdict\": \"fail\""),
        "{unavailable}"
    );

    let panic = object_with_string(
        &tests,
        "id",
        "warrant/b1_tuple/example/step_panics_without_a_result",
    );
    let panic_op = operation(panic, "step");
    assert_eq!(number(panic_op, "calls_attempted"), 1, "{panic_op}");
    assert_eq!(number(panic_op, "calls_completed"), 0, "{panic_op}");
    assert_eq!(
        number(panic_op, "host_unreachable"),
        0,
        "a panic is not typed host-unreachable"
    );
    assert_eq!(
        number(panic_op, "worker_entered"),
        1,
        "export panic follows worker entry"
    );
    assert_eq!(
        number(panic_op, "heap_measurements"),
        1,
        "panic still finalizes the worker window"
    );
    assert!(panic.contains("\"verdict\": \"fail\""), "{panic}");

    let cap = object_with_string(
        &tests,
        "id",
        "warrant/b1_tuple/example/step_crosses_the_observer_cap",
    );
    let cap_op = operation(cap, "step");
    assert_eq!(number(cap_op, "calls_attempted"), 1, "{cap_op}");
    assert_eq!(number(cap_op, "worker_entered"), 1, "{cap_op}");
    assert_eq!(
        number(cap_op, "heap_measurements"),
        0,
        "a cap trip has no finalized peak"
    );
    assert!(runner::has_null(cap_op, "max_peak"), "{cap_op}");
    assert_eq!(number(cap_op, "heap_bound_checks"), 0, "{cap_op}");
    assert!(cap.contains("\"verdict\": \"fail\""), "{cap}");

    let narrow_unreachable = object_with_string(
        &tests,
        "id",
        "warrant/b1_tuple/example/narrow_host_unreachable",
    );
    let narrow = operation(narrow_unreachable, "narrow");
    assert_eq!(number(narrow, "calls_attempted"), 1, "{narrow}");
    assert_eq!(number(narrow, "calls_completed"), 0, "{narrow}");
    assert_eq!(number(narrow, "host_unreachable"), 1, "{narrow}");
    assert_eq!(number(narrow, "worker_entered"), 0, "{narrow}");

    let refusal = object_with_string(
        &tests,
        "id",
        "warrant/b1_tuple/example/raw_dropglue_nonclone_is_refused",
    );
    let raw = operation(refusal, "raw");
    assert_eq!(number(raw, "calls_attempted"), 1, "{raw}");
    assert_eq!(number(raw, "calls_completed"), 0, "{raw}");
    assert_eq!(
        number(raw, "host_unreachable"),
        0,
        "observer refusal is not typed conversion failure"
    );
    assert_eq!(
        number(raw, "worker_entered"),
        1,
        "export finishes before Clone refusal"
    );
    assert_eq!(
        number(raw, "heap_measurements"),
        1,
        "refusal retains the finalized export peak"
    );
    assert!(raw.contains("\"kind\": \"observer-refusal\""), "{raw}");
    assert!(
        harness::b1_tuple_subject::RAW_CALLS.load(std::sync::atomic::Ordering::Relaxed) > 0,
        "non-Clone drop-glue export is attempted in the positive fixture"
    );

    let raw_panic = object_with_string(
        &tests,
        "id",
        "warrant/b1_tuple/example/raw_subject_panic_becomes_a_real_error_value",
    );
    let raw_panic_obs = operation(raw_panic, "raw");
    assert_eq!(
        number(raw_panic_obs, "calls_attempted"),
        1,
        "{raw_panic_obs}"
    );
    assert_eq!(
        number(raw_panic_obs, "calls_completed"),
        1,
        "a normalized Err is a usable result"
    );
    assert_eq!(
        number(raw_panic_obs, "host_unreachable"),
        0,
        "{raw_panic_obs}"
    );
    assert_eq!(
        number(raw_panic_obs, "heap_measurements"),
        1,
        "a normalized panic still finalizes its measured allocation window"
    );
    assert_eq!(
        number(raw_panic_obs, "heap_bound_checks"),
        1,
        "{raw_panic_obs}"
    );
    assert_eq!(
        number(raw_panic_obs, "heap_bound_violations"),
        0,
        "{raw_panic_obs}"
    );
    assert!(raw_panic.contains("\"verdict\": \"pass\""), "{raw_panic}");

    for id in [
        "warrant/b1_tuple/example/recoverable_panic_keeps_telemetry",
        "warrant/b1_tuple/table/panic_table",
        "warrant/b1_tuple/property/recoverable_panic_property_row",
        "warrant/b1_tuple/fuzz/recoverable_panic_property_row",
    ] {
        let entry = object_with_string(&tests, "id", id);
        assert_recoverable_panic_row(entry);
    }
    assert!(
        harness::b1_tuple_subject::EXPLODE_CALLS.load(std::sync::atomic::Ordering::Relaxed) > 0,
        "the positive example/table/property/fuzz panic paths invoke the real subject"
    );

    let negctls: Vec<_> = tests
        .iter()
        .copied()
        .filter(|entry| entry.contains("\"kind\": \"negctl\""))
        .collect();
    assert!(
        !negctls.is_empty(),
        "the tuple fault must produce real negative controls"
    );
    assert!(negctls
        .iter()
        .all(|entry| !entry.contains("operation_observations")));
}
