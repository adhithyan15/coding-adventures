//! IC19 P0 acceptance, against the decoders as they are on main today.
//!
//! The check is **red**: the JPEG decoder gets 4:2:0, restart markers,
//! greyscale and truncated files wrong. `known.tsv` lists exactly those
//! failures, so CI is green now and turns red the moment one is added or one
//! is fixed without removing its row.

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

use gallery_corpus::{Manifest, ManifestLimits};
use image_oracle::{
    check_corpus, CheckKind, CommittedReference, KnownList, Report, RunLimits, Verdict,
};
use toy_gallery::codecs::{Gif, Jpeg};
use toy_gallery::host::DirStore;

fn run(known: &KnownList) -> Report {
    let store = DirStore::new(support::corpus_dir());
    let manifest = Manifest::load(&store, "manifest.tsv", &ManifestLimits::default()).unwrap();
    check_corpus(
        &manifest,
        &store,
        &[
            &Jpeg {
                max_pixels: 1 << 24,
            },
            &Gif {
                max_pixels: 1 << 24,
            },
        ],
        &CommittedReference::new(&store, 1 << 20, 1 << 24),
        known,
        RunLimits::default(),
    )
}

#[test]
fn main_is_red_exactly_where_known_tsv_says() {
    let text = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/known.tsv")).unwrap();
    let known = KnownList::parse(&text).unwrap();
    let report = run(&known);
    assert!(report.passed(), "{}", report.render());

    // And without the list it is red, on the bugs P0 exists to catch.
    let report = run(&KnownList::default());
    assert!(!report.passed());
    let failed: BTreeSet<(&str, CheckKind, Verdict)> = report
        .unexpected()
        .map(|o| (o.case.as_str(), o.check, o.verdict))
        .collect();
    assert_eq!(failed.len(), known.len());
    for expected in [
        ("jpeg-420-r0-33x29", CheckKind::Pixels, Verdict::Mismatch),
        ("jpeg-444-rmcu-33x29", CheckKind::Pixels, Verdict::Mismatch),
        ("jpeg-444-rmcu-33x29", CheckKind::Restart, Verdict::Mismatch),
        ("jpeg-grey-r0-9x7", CheckKind::Pixels, Verdict::FalseRefusal),
        ("jpeg-444-r0-33x29", CheckKind::Prefix, Verdict::FalseAccept),
    ] {
        assert!(failed.contains(&expected), "{expected:?}");
    }
    // The GIF code-width bugs are fixed (pull request 23304): no GIF case
    // fails, listed or not.
    assert!(!failed.iter().any(|&(case, _, _)| case.starts_with("gif-")));
    // 4:4:4 without restarts is what main gets right.
    assert!(!failed.contains(&("jpeg-444-r0-33x29", CheckKind::Pixels, Verdict::Mismatch)));
}
