//! Runtime checks for generated V9 model-only claim suites.

use coding_adventures_test_bootstrap::run::Options;

extern crate self as v9_lemmas;

pub fn unused(a: u8, b: u8) -> u8 {
    a.wrapping_add(b)
}

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    include!("generated/v9_lemmas.rs");
}

#[test]
fn generated_lemmas_exhaust_the_empty_and_finite_products() {
    let (true_result, true_stats) = harness::exh_closed_true(harness::Fault::None);
    assert_eq!(true_result, coding_adventures_test_bootstrap::Verdict::Pass);
    assert_eq!(true_stats.cases, 1);

    let (false_result, false_stats) = harness::exh_closed_false(harness::Fault::None);
    assert!(matches!(
        false_result,
        coding_adventures_test_bootstrap::Verdict::Fail { .. }
    ));
    assert_eq!(false_stats.cases, 1, "the empty binder product is one case");

    let (finite_result, finite_stats) = harness::exh_finite_model(harness::Fault::None);
    assert_eq!(
        finite_result,
        coding_adventures_test_bootstrap::Verdict::Pass
    );
    assert_eq!(finite_stats.cases, 256);

    let (zero_result, zero_stats) = harness::exh_zero_admitted(harness::Fault::None);
    assert!(matches!(
        &zero_result,
        coding_adventures_test_bootstrap::Verdict::Fail { failure_id, message }
            if *failure_id == "property-exhausted" && message.contains("W0601")
    ));
    assert_eq!(zero_stats.cases, 0);
    assert_eq!(zero_stats.discarded, 256);
}

#[test]
fn suite_registers_lemmas_only_and_keeps_false_result_visible() {
    let suite = harness::build_suite(harness::Fault::None);
    let mut tap = Vec::new();
    let (summary, outcomes) = suite
        .run_recorded(&Options::default(), &mut tap)
        .expect("suite runs");
    assert_eq!((summary.passed, summary.failed), (2, 2));
    assert!(!summary.bailed);
    assert_eq!(outcomes.len(), 4);
    assert!(outcomes.iter().all(|row| row.id.contains("/lemma/")));
    assert!(outcomes.iter().all(|row| !row.id.contains("/exhaustive/")));
    assert!(outcomes.iter().all(|row| !row.id.contains("/property/")));
    assert!(outcomes.iter().all(|row| !row.id.contains("/fuzz/")));
    assert!(outcomes.iter().all(|row| !row.id.contains("/negctl/")));
    assert!(outcomes
        .iter()
        .any(|row| row.id.ends_with("/closed_false") && !row.passed()));
    assert!(outcomes
        .iter()
        .any(|row| row.id.ends_with("/zero_admitted") && !row.passed()));
    assert!(String::from_utf8(tap).unwrap().contains("W0601"));
}
