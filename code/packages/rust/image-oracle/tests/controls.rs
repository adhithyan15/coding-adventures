//! The oracle is itself on trial (IC19 section 3e): a deliberately broken
//! decoder must turn the run red, on the cases its defect touches, and a
//! correct one must leave it green.

// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic_in_result_fn
)]

mod support;

use std::collections::BTreeSet;

use gallery_corpus::Format;
use image_oracle::{
    check_corpus, CheckKind, CommittedReference, KnownList, Report, RunLimits, Verdict,
};
use support::{committed, Defect, Truth};

fn run(jpeg: Defect, gif: Defect) -> Report {
    let (store, manifest) = committed();
    let jpeg = Truth::new(Format::Jpeg, &store, &manifest, jpeg);
    let gif = Truth::new(Format::Gif, &store, &manifest, gif);
    check_corpus(
        &manifest,
        &store,
        &[&jpeg, &gif],
        &CommittedReference::new(&store, 1 << 20, 1 << 24),
        &KnownList::default(),
        RunLimits {
            prefix_step: 37,
            ..RunLimits::default()
        },
    )
}

/// The `(case, check, verdict)` of every failure.
fn failures(report: &Report) -> Vec<(String, CheckKind, Verdict)> {
    report
        .unexpected()
        .map(|o| (o.case.clone(), o.check, o.verdict))
        .collect()
}

fn cases(report: &Report, check: CheckKind) -> BTreeSet<String> {
    failures(report)
        .into_iter()
        .filter(|(_, c, _)| *c == check)
        .map(|(case, _, _)| case)
        .collect()
}

#[test]
fn a_correct_decoder_passes_every_check() {
    let report = run(Defect::None, Defect::None);
    assert!(report.passed(), "{}", report.render());
    // 85 cases x (pixels, repeat, prefix) + 48 restart twins.
    assert_eq!(report.outcomes.len(), 85 * 3 + 48);
    assert!(report
        .render()
        .ends_with("checks=303 unexpected=0 known=0 stale=0 result=pass\n"));
}

#[test]
fn nearest_neighbour_chroma_is_caught() {
    let report = run(Defect::NearestChroma, Defect::None);
    assert!(!report.passed());
    let wrong = cases(&report, CheckKind::Pixels);
    for id in [
        "jpeg-420-r0-33x29",
        "jpeg-420-rmcu-17x16",
        "jpeg-420-rrow-9x7",
    ] {
        assert!(wrong.contains(id), "{id}: {wrong:?}");
    }
    assert!(failures(&report).iter().all(|f| f.2 == Verdict::Mismatch));
}

#[test]
fn ignored_restart_markers_are_caught_by_pixels_and_by_the_twin_relation() {
    let report = run(Defect::IgnoresRestart, Defect::None);
    for check in [CheckKind::Pixels, CheckKind::Restart] {
        let wrong = cases(&report, check);
        assert!(wrong.contains("jpeg-420-rmcu-33x29"), "{wrong:?}");
        assert!(wrong.contains("jpeg-444-rrow-17x16"), "{wrong:?}");
        assert!(wrong.iter().all(|id| !id.contains("-r0-")), "{wrong:?}");
    }
}

#[test]
fn a_lost_row_a_clean_prefix_and_a_narrow_lzw_table_are_caught() {
    let report = run(Defect::DropsLastRow, Defect::None);
    assert!(cases(&report, CheckKind::Pixels).len() >= 70);

    let report = run(Defect::CleanOkOnPrefix, Defect::None);
    assert!(cases(&report, CheckKind::Pixels).is_empty());
    let accepted = failures(&report);
    assert!(accepted.len() >= 72, "{}", accepted.len());
    assert!(accepted
        .iter()
        .all(|f| f.1 == CheckKind::Prefix && f.2 == Verdict::FalseAccept));

    let report = run(Defect::None, Defect::NarrowLzw);
    let wrong = failures(&report);
    assert!(wrong
        .iter()
        .all(|f| f.0.starts_with("gif-") && f.2 == Verdict::FalseRefusal));
    assert!(wrong.iter().any(|f| f.0 == "gif-noise-256c-100x100"));
    assert!(!wrong.iter().any(|f| f.0 == "gif-solid-2c-1x1"));
}

#[test]
fn ignored_transparency_is_caught_by_its_fixture() {
    let report = run(Defect::None, Defect::IgnoresTransparency);
    assert_eq!(
        cases(&report, CheckKind::Pixels),
        BTreeSet::from(["gif-transparent-4c-9x7".to_string()])
    );
}
