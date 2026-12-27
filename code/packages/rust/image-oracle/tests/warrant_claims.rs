//! Each row of the warrant, stated against the code by hand. No Warrant
//! harness generates these; if a row changes, change this file with it.
//! Warrant: `code/specs/image-oracle.warrant`.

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

use image_oracle::pnm::{from_raster, PnmError};

#[test]
fn from_raster_rows() {
    let data = |channels, raster: &[u8]| from_raster(1, 1, channels, raster, 1).map(|p| p.data);
    assert_eq!(data(1, &[7]), Ok(vec![7, 7, 7, 255]));
    assert_eq!(data(3, &[1, 2, 3]), Ok(vec![1, 2, 3, 255]));
    assert_eq!(data(4, &[1, 2, 3, 0]), Ok(vec![1, 2, 3, 0]));
    assert_eq!(data(3, &[1, 2]), Err(PnmError::Length));
    for unknown in [0, 2, 5] {
        assert_eq!(data(unknown, &vec![0; unknown]), Err(PnmError::Length));
    }
    for (width, height, max) in [(2, 1, 1), (0, 1, 1), (1, 0, 1), (1, 1, 0)] {
        let refused = from_raster(width, height, 1, &[0, 0], max);
        assert_eq!(refused, Err(PnmError::Size), "{width}x{height} {max}");
    }
}
