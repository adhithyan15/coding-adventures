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
}

#[path = "support/b1_runner.rs"]
#[allow(dead_code)]
mod runner;

use std::path::Path;
use std::process::Command;

use runner::{number, object_with_string, objects_in_array};

const SPEC: &str = include_str!("fixtures/d202a_fuzz.warrant");
const BINDINGS: &str = include_str!("fixtures/d202a_fuzz.bindings");
const SUBJECT: &[u8] = include_bytes!("support/d202a_fuzz_subject.rs");

#[test]
fn fuzz_negctl_requires_admitted_claim_execution() {
    const EMIT_SRC: &str = "D202A_EMIT_SRC";
    if let Some(src) = std::env::var_os(EMIT_SRC) {
        let exit = harness::run_main(Path::new(&src));
        eprintln!(
            "D202A_NATIVE_ENTRIES={}, {}, {}",
            harness::d202a_fuzz_subject::echo_entries(),
            harness::d202a_fuzz_subject::same_u64_entries(),
            harness::d202a_fuzz_subject::never_entries(),
        );
        std::process::exit(exit);
    }

    harness::d202a_fuzz_subject::reset_entries();
    let package = runner::prepare_fixture_package("d202a_fuzz", SPEC, BINDINGS, SUBJECT);
    let out = package.join("evidence/test-manifest.json");
    let src = package.join("src");
    let output = Command::new(std::env::current_exe().expect("integration-test executable"))
        .env(EMIT_SRC, &src)
        .env("RUST_TEST_NOCAPTURE", "1")
        .env("WARRANT_EVIDENCE_OUT", &out)
        .env_remove("WARRANT_EVIDENCE_FAULT")
        .env_remove("WARRANT_EVIDENCE_FILTER")
        .env_remove("WARRANT_EVIDENCE_ATTACK")
        .output()
        .expect("run actual generated run_main child");
    assert_eq!(
        output.status.code(),
        Some(1),
        "intentional empty claims fail"
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1..24"));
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
        "same_u64 was entered by admitted fuzz input"
    );
    assert_eq!(
        counts.next().unwrap(),
        0,
        "zero-admission operation never entered"
    );
    assert!(counts.next().is_none());

    let manifest = std::fs::read_to_string(&out).expect("real writer output exists");
    assert!(manifest.contains("\"schema\": \"warrant-test-evidence-v1\""));
    let tests = objects_in_array(&manifest, "tests");

    let zero = object_with_string(&tests, "id", "warrant/d202a_fuzz/fuzz/zero_echo");
    assert!(zero.contains("\"verdict\": \"fail\""), "{zero}");
    assert!(zero.contains("\"admitted\": 0"), "{zero}");

    let admitted = object_with_string(&tests, "id", "warrant/d202a_fuzz/fuzz/echo_is_identity");
    assert!(admitted.contains("\"verdict\": \"pass\""), "{admitted}");
    assert!(number(admitted, "admitted") > 0, "{admitted}");

    let scoped = object_with_string(
        &tests,
        "id",
        "warrant/d202a_fuzz/negctl/fuzz/echo/bool-field-flip",
    );
    assert!(scoped.contains("\"verdict\": \"pass\""), "{scoped}");
    assert!(scoped.contains("echo_is_identity"), "{scoped}");
    assert!(!scoped.contains("zero_echo"), "{scoped}");

    let collecting = object_with_string(
        &tests,
        "id",
        "warrant/d202a_fuzz/negctl/fuzz/same_u64/bool-field-flip",
    );
    assert!(collecting.contains("\"verdict\": \"pass\""), "{collecting}");
    assert!(collecting.contains("same_u64_agrees"), "{collecting}");
    assert!(!collecting.contains("zero_same"), "{collecting}");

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
    assert!(
        !no_admission.contains("\"caught_by\": \"zero_only\""),
        "{no_admission}"
    );
}
