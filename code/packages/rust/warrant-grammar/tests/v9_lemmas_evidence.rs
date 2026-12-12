//! Runtime checks for generated V9 model-only claim suites.

use coding_adventures_test_bootstrap::run::Options;
use std::sync::Mutex;

static MANIFEST_ENV: Mutex<()> = Mutex::new(());

extern crate self as v9_lemmas;

pub fn unused(a: u8, b: u8) -> u8 {
    a.wrapping_add(b)
}

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    include!("generated/v9_lemmas.rs");
}

fn manifest_row<'a>(manifest: &'a str, id: &str) -> &'a str {
    let marker = format!("\"id\": \"{id}\"");
    let at = manifest.find(&marker).expect("lemma ID is serialized");
    let start = manifest[..at].rfind('{').expect("row object start");
    let end = at + manifest[at..].find('}').expect("row object end") + 1;
    &manifest[start..end]
}

#[test]
fn generated_lemmas_exhaust_the_empty_and_finite_products() {
    let _guard = MANIFEST_ENV.lock().unwrap();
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

    let (record_result, record_stats) = harness::exh_finite_record(harness::Fault::None);
    assert_eq!(
        record_result,
        coding_adventures_test_bootstrap::Verdict::Pass
    );
    assert_eq!(record_stats.cases, 512);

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
    let _guard = MANIFEST_ENV.lock().unwrap();
    let suite = harness::build_suite(harness::Fault::None);
    let mut tap = Vec::new();
    let (summary, outcomes) = suite
        .run_recorded(&Options::default(), &mut tap)
        .expect("suite runs");
    assert_eq!((summary.passed, summary.failed), (3, 2));
    assert!(!summary.bailed);
    assert_eq!(outcomes.len(), 5);
    assert!(outcomes.iter().all(|row| row.id.contains("/lemma/")));
    assert!(outcomes.iter().all(|row| !row.id.contains("/exhaustive/")));
    assert!(outcomes.iter().all(|row| !row.id.contains("/property/")));
    assert!(outcomes.iter().all(|row| !row.id.contains("/fuzz/")));
    assert!(outcomes.iter().all(|row| !row.id.contains("/negctl/")));
    assert!(
        outcomes
            .iter()
            .any(|row| row.id.ends_with("/closed_false") && !row.passed())
    );
    assert!(
        outcomes
            .iter()
            .any(|row| row.id.ends_with("/zero_admitted") && !row.passed())
    );
    assert!(String::from_utf8(tap).unwrap().contains("W0601"));

    let path = std::env::temp_dir()
        .canonicalize()
        .expect("canonical temp directory")
        .join(format!("v9-lemmas-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&path);
    std::env::set_var("WARRANT_EVIDENCE_OUT", &path);
    harness::write_manifest_for(&outcomes).expect("write evidence manifest");
    std::env::remove_var("WARRANT_EVIDENCE_OUT");
    let manifest = std::fs::read_to_string(&path).expect("generated manifest is written");
    let _ = std::fs::remove_file(&path);
    assert!(manifest.contains("\"kind\": \"lemma\""));
    assert!(manifest.contains("\"op\": \"\""));
    assert!(manifest.contains("\"cases\": 1"));
    assert!(manifest.contains("\"discarded\": 0"));
    assert!(manifest.contains("\"admitted\": 1"));
    assert!(manifest.contains("\"cases\": 0"));
    assert!(manifest.contains("\"discarded\": 256"));
    assert!(manifest.contains("\"admitted\": 0"));
    assert!(!manifest.contains("\"fault\""));
    assert!(!manifest.contains("\"target\""));
    assert!(!manifest.contains("\"caught_by\""));
    let true_row = manifest_row(&manifest, "warrant/v9_lemmas/lemma/closed_true");
    assert!(true_row.contains("\"kind\": \"lemma\""));
    assert!(true_row.contains("\"op\": \"\""));
    assert!(true_row.contains("\"cases\": 1"));
    assert!(true_row.contains("\"discarded\": 0"));
    assert!(true_row.contains("\"admitted\": 1"));
    assert!(true_row.contains("\"verdict\": \"pass\""));
    let false_row = manifest_row(&manifest, "warrant/v9_lemmas/lemma/closed_false");
    assert!(false_row.contains("\"cases\": 1"));
    assert!(false_row.contains("\"discarded\": 0"));
    assert!(false_row.contains("\"verdict\": \"fail\""));
    let empty_row = manifest_row(&manifest, "warrant/v9_lemmas/lemma/zero_admitted");
    assert!(empty_row.contains("\"cases\": 0"));
    assert!(empty_row.contains("\"discarded\": 256"));
    assert!(empty_row.contains("\"admitted\": 0"));
    assert!(empty_row.contains("\"verdict\": \"fail\""));
}
