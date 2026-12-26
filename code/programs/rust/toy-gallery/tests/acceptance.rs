//! IC19 P0 acceptance, on the committed corpus.
//!
//! P0 was red on the decoders it was written against: 4:2:0, restart markers,
//! greyscale, truncated files and GIF code widths. Those are fixed (pull
//! requests 23315 and 23304), so the check is clean and `known.tsv` has no
//! rows. A new failure turns it red; so would a row left behind.
//!
//! A green check proves little unless the same check can go red. The control
//! below is our own JPEG adapter with one thing removed, the damage flag, and
//! the corpus catches it.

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

use gallery_corpus::{Format, Manifest, ManifestLimits};
use image_oracle::{
    check_corpus, CheckKind, CodecUnderTest, CommittedReference, Decoded, KnownList, Refusal,
    Report, RunLimits, Verdict,
};
use toy_gallery::codecs::{Gif, Jpeg};
use toy_gallery::host::DirStore;

const PIXELS: u64 = 1 << 24;

fn run(jpeg: &dyn CodecUnderTest, known: &KnownList) -> Report {
    let store = DirStore::new(support::corpus_dir());
    let manifest = Manifest::load(&store, "manifest.tsv", &ManifestLimits::default()).unwrap();
    check_corpus(
        &manifest,
        &store,
        &[jpeg, &Gif { max_pixels: PIXELS }],
        &CommittedReference::new(&store, 1 << 20, PIXELS),
        known,
        RunLimits::default(),
    )
}

/// The unguarded twin of [`Jpeg`]: the same decoder and the same pictures,
/// with every warning thrown away.
struct DropsDamage(Jpeg);

impl CodecUnderTest for DropsDamage {
    fn format(&self) -> Format {
        Format::Jpeg
    }

    fn decode(&self, bytes: &[u8]) -> Result<Decoded, Refusal> {
        self.0.decode(bytes).map(|decoded| Decoded {
            damaged: false,
            ..decoded
        })
    }
}

#[test]
fn the_committed_corpus_is_clean_and_dropping_the_damage_flag_is_not() {
    let text = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/known.tsv")).unwrap();
    let known = KnownList::parse(&text).unwrap();
    let jpeg = Jpeg { max_pixels: PIXELS };
    let report = run(&jpeg, &known);
    assert!(report.passed(), "{}", report.render());

    let report = run(&DropsDamage(jpeg), &KnownList::default());
    assert!(!report.passed());
    let failed: BTreeSet<(&str, CheckKind, Verdict)> = report
        .unexpected()
        .map(|o| (o.case.as_str(), o.check, o.verdict))
        .collect();
    // Only the prefix check looks at damaged files, and it must see them.
    assert!(failed
        .iter()
        .all(|&(_, check, verdict)| check == CheckKind::Prefix && verdict == Verdict::FalseAccept));
    assert!(failed.contains(&(
        "jpeg-444-r0-33x29",
        CheckKind::Prefix,
        Verdict::FalseAccept
    )));
}
