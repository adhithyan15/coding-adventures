//! Each row of the warrant, stated against the code by hand. No Warrant
//! harness generates these; if a row changes, change this file with it.
//! Warrant: `code/specs/toy-gallery.warrant`.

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

use support::{At, Shelf};
use toy_gallery::app::{ingest, GalleryLimits, IngestError, Upload};

#[test]
fn ingest_rows() {
    let run = |name: usize, caption: usize, file: &[u8]| {
        let upload = Upload {
            name: &"n".repeat(name),
            caption: &"c".repeat(caption),
            bytes: file,
        };
        let limits = GalleryLimits::default();
        ingest(&mut Shelf::default(), &At(0), &[], &limits, &upload).unwrap_err()
    };
    assert_eq!(run(256, 0, b""), IngestError::BadName);
    assert_eq!(run(255, 2001, b""), IngestError::BadCaption);
    assert_eq!(
        run(255, 2000, &vec![0; (16 << 20) + 1]),
        IngestError::TooLarge
    );
    assert_eq!(run(0, 0, b""), IngestError::UnknownFormat);
    assert_eq!(run(0, 0, b"\x89PNG\r\n\x1a\n"), IngestError::UnknownFormat);
    assert_eq!(run(0, 0, b"GI"), IngestError::UnknownFormat);
}
