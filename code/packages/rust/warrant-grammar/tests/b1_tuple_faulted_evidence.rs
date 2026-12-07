//! A direct faulted `build_suite` run has no environment fault selector. It
//! must be refused as an accepted observation artifact.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b1_tuple_subject {
        include!("support/b1_tuple_subject.rs");
    }
    include!("generated/b1_tuple_evidence.rs");
}

#[test]
fn direct_faulted_suite_cannot_publish_accepted_observations() {
    use coding_adventures_test_bootstrap::run::{Options, Suite};

    let path = std::env::temp_dir()
        .canonicalize()
        .expect("canonical temp directory")
        .join("vos-d005b1-fixtures")
        .join("direct-faulted")
        .join("evidence/test-manifest.json");
    let _ = std::fs::remove_file(&path);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("artifact directory");
    std::env::remove_var("WARRANT_EVIDENCE_FAULT");
    std::env::remove_var("WARRANT_EVIDENCE_FILTER");
    std::env::remove_var("WARRANT_EVIDENCE_ATTACK");
    std::env::set_var("WARRANT_EVIDENCE_OUT", &path);

    let suite: Suite = harness::build_suite(harness::Fault::DropStateUpdate);
    let mut tap = Vec::new();
    let (_summary, outcomes) = suite
        .run_recorded(&Options::default(), &mut tap)
        .expect("faulted suite executes for diagnostics");
    harness::write_manifest_for(&outcomes)
        .expect("refuse publication without attempting I/O");
    std::env::remove_var("WARRANT_EVIDENCE_OUT");

    assert!(
        !path.exists(),
        "a direct faulted run is not a valid accepted evidence artifact"
    );
}
