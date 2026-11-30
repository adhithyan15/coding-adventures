//! Compiled D005b1 Bytes observer fixture; this binary owns one observer.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b1_bytes_subject {
        include!("support/b1_bytes_subject.rs");
    }
    include!("generated/b1_bytes_evidence.rs");

    /// Test-only adapter computes the same framed source digest the generated
    /// main path uses, then delegates bytes unchanged to the real writer.
    pub fn write_manifest_for_source(outcomes: &[Outcome], src_dir: &std::path::Path) {
        let framed = manifest::source_tree_framing(src_dir).expect("frame prepared fixture source");
        let digest = sha256_hex(&framed);
        let mut stored = lock_or_recover(&SOURCE_SHA256);
        assert!(
            stored.is_empty(),
            "source pin is initialized once per harness process"
        );
        assert!(!digest.is_empty(), "the source tree has a framed digest");
        *stored = digest.clone();
        drop(stored);
        let output = std::env::var_os("WARRANT_EVIDENCE_OUT").expect("writer output is set");
        write_manifest_for(outcomes);
        let written =
            std::fs::read_to_string(output).expect("real generated writer emitted the manifest");
        assert!(written.contains(&format!("\"source_sha256\": \"{digest}\"")));
        assert!(written.contains(&format!("\"spec_sha256\": \"{SPEC_SHA256}\"")));
    }
}

#[path = "support/b1_runner.rs"]
#[allow(dead_code)]
mod runner;

use harness::Fault;
use runner::{number, object_with_string, objects_in_array, operation, run_suite};

#[test]
fn bytes_heap_post_output_rows_keep_independent_results() {
    let run = run_suite(
        harness::build_suite(Fault::None),
        "b1_bytes",
        include_str!("fixtures/b1_bytes.warrant"),
        include_str!("fixtures/b1_bytes.bindings"),
        include_bytes!("support/b1_bytes_subject.rs"),
        harness::write_manifest_for_source,
    );
    assert!(
        !run.manifest.is_empty(),
        "real writer output at {}",
        run.manifest_path.display()
    );
    let tests = objects_in_array(&run.manifest, "tests");

    let honest = object_with_string(&tests, "id", "warrant/b1_bytes/example/transform_honest");
    assert!(honest.contains("\"verdict\": \"pass\""), "{honest}");
    let observation = operation(honest, "transform");
    assert_eq!(number(observation, "calls_attempted"), 1, "{observation}");
    assert_eq!(number(observation, "calls_completed"), 1, "{observation}");
    assert_eq!(number(observation, "worker_entered"), 1, "{observation}");
    assert_eq!(number(observation, "heap_measurements"), 1, "{observation}");
    assert_eq!(number(observation, "heap_bound_checks"), 1, "{observation}");
    assert_eq!(
        number(observation, "post_outside_refinement"),
        0,
        "{observation}"
    );
    let rows = objects_in_array(observation, "post_rows");
    assert_eq!(rows.len(), 2, "{observation}");
    assert_eq!(number(rows[0], "satisfied"), 1, "{observation}");
    assert_eq!(number(rows[1], "satisfied"), 1, "{observation}");

    let heap = object_with_string(&tests, "id", "warrant/b1_bytes/example/transform_heap_only");
    let heap_obs = operation(heap, "transform");
    assert_eq!(number(heap_obs, "heap_bound_violations"), 1, "{heap_obs}");
    assert_eq!(
        number(objects_in_array(heap_obs, "post_rows")[0], "satisfied"),
        1,
        "{heap_obs}"
    );

    let post = object_with_string(&tests, "id", "warrant/b1_bytes/example/transform_post_only");
    let post_obs = operation(post, "transform");
    assert_eq!(
        number(objects_in_array(post_obs, "post_rows")[0], "violated"),
        1,
        "{post_obs}"
    );

    let triple = object_with_string(
        &tests,
        "id",
        "warrant/b1_bytes/example/transform_heap_post_output",
    );
    let triple_obs = operation(triple, "transform");
    assert_eq!(
        number(triple_obs, "heap_bound_violations"),
        1,
        "{triple_obs}"
    );
    assert_eq!(
        number(objects_in_array(triple_obs, "post_rows")[0], "violated"),
        1,
        "{triple_obs}"
    );

    let output = tests
        .iter()
        .copied()
        .find(|entry| {
            entry.contains("/transform/output-bound") && entry.contains("\"op\": \"transform\"")
        })
        .unwrap_or_else(|| {
            panic!(
                "missing synthetic output-bound row in {}",
                run.manifest_path.display()
            )
        });
    let output_obs = operation(output, "transform");
    assert_eq!(
        number(output_obs, "output_checks"),
        number(output_obs, "calls_completed"),
        "{output_obs}"
    );
    assert_eq!(
        number(output_obs, "output_passed")
            + number(output_obs, "output_violations")
            + number(output_obs, "output_unevaluable"),
        number(output_obs, "output_checks"),
        "{output_obs}"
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
