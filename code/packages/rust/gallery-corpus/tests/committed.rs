//! The committed corpus is complete, well formed and unchanged.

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

use gallery_corpus::cases::{jpeg_matrix, GIF_BEHAVIOUR_CASES, GIF_CASES};
use gallery_corpus::manifest::read_verified;
use gallery_corpus::{ByteStore, Format, Manifest, ManifestLimits, MemoryStore};

/// The fixtures, loaded into the in-memory store.
fn committed() -> (MemoryStore, Manifest) {
    let root = support::fixtures();
    let mut store = MemoryStore::new();
    let text = std::fs::read(root.join("manifest.tsv")).unwrap();
    let manifest = Manifest::parse(&text, &ManifestLimits::default()).unwrap();
    store.insert("manifest.tsv", text);
    for case in manifest.cases() {
        for name in [&case.input, &case.reference] {
            store.insert(name, std::fs::read(root.join(name)).unwrap());
        }
    }
    (store, manifest)
}

#[test]
fn the_manifest_lists_exactly_the_enumerated_cases() {
    let (_, manifest) = committed();
    let expected: BTreeSet<String> = jpeg_matrix()
        .iter()
        .map(|c| c.id())
        .chain(GIF_CASES.iter().map(|c| c.id()))
        .chain(GIF_BEHAVIOUR_CASES.map(String::from))
        .collect();
    let found: BTreeSet<String> = manifest.cases().iter().map(|c| c.id.clone()).collect();
    assert_eq!(found, expected);
    assert_eq!(jpeg_matrix().len(), 72);
    for cell in jpeg_matrix() {
        let case = manifest.case(&cell.id()).unwrap();
        assert_eq!((case.width, case.height), (cell.width, cell.height));
        assert_eq!(case.twin, cell.twin_id());
        assert_eq!(case.format, Format::Jpeg);
        assert!(case.supported);
    }
}

#[test]
fn every_file_has_its_digest_and_fits_the_budget() {
    let (store, manifest) = committed();
    let mut total = 0;
    for case in manifest.cases() {
        for (name, digest) in [
            (&case.input, &case.input_sha256),
            (&case.reference, &case.reference_sha256),
        ] {
            let bytes = read_verified(&store, name, digest, 64 * 1024).unwrap();
            total += bytes.len();
        }
        let (width, height) = (case.width, case.height);
        let (header, channels) = if case.reference.ends_with(".pam") {
            let pam = "DEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n";
            (format!("P7\nWIDTH {width}\nHEIGHT {height}\n{pam}"), 4)
        } else {
            (format!("P6\n{width} {height}\n255\n"), 3)
        };
        let reference = store.read(&case.reference, 64 * 1024).unwrap();
        assert!(reference.starts_with(header.as_bytes()), "{}", case.id);
        let raster = channels * width as usize * height as usize;
        assert_eq!(reference.len(), header.len() + raster);
    }
    assert!(total < 2 * 1024 * 1024, "{total}");
}

/// The committed JPEG inputs really use the axis they claim.
#[test]
fn restart_cases_carry_restart_markers_when_there_is_more_than_one_mcu() {
    let (store, _) = committed();
    let has_dri = |id: &str| {
        let bytes = store.read(&format!("jpeg/{id}.jpg"), 1 << 20).unwrap();
        bytes.windows(2).any(|w| w == [0xFF, 0xDD])
    };
    let has_rst = |id: &str| {
        let bytes = store.read(&format!("jpeg/{id}.jpg"), 1 << 20).unwrap();
        bytes
            .windows(2)
            .any(|w| w[0] == 0xFF && (0xD0..=0xD7).contains(&w[1]))
    };
    for cell in jpeg_matrix() {
        let restarting = cell.twin_id().is_some();
        assert_eq!(has_dri(&cell.id()), restarting, "{}", cell.id());
        if restarting && cell.width == 33 {
            assert!(has_rst(&cell.id()), "{}", cell.id());
        }
    }
}
