//! The enumerated cases: their ids, twins and `cjpeg` arguments, pinned as
//! written in the specification (IC19), and the source pictures at their edges.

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

use gallery_corpus::cases::{
    jpeg_matrix, Fill, GifCase, JpegCase, Restart, Sampling, GIF_CASES, JPEG_SIZES, RESTARTS,
    SAMPLINGS,
};
use gallery_corpus::sources::{gif_source, MAX_SOURCE_SIDE};

#[test]
fn the_matrix_is_every_sampling_restart_and_size_once() {
    let cases = jpeg_matrix();
    assert_eq!(
        cases.len(),
        SAMPLINGS.len() * RESTARTS.len() * JPEG_SIZES.len()
    );
    let ids: std::collections::BTreeSet<String> = cases.iter().map(|c| c.id()).collect();
    assert_eq!(ids.len(), cases.len());
}

#[test]
fn each_sampling_has_its_tag_and_cjpeg_arguments() {
    let rows: [(Sampling, &str, &[&str]); 6] = [
        (Sampling::S444, "444", &["-sample", "1x1"]),
        (Sampling::S422, "422", &["-sample", "2x1"]),
        (Sampling::S440, "440", &["-sample", "1x2"]),
        (Sampling::S420, "420", &["-sample", "2x2"]),
        (Sampling::S411, "411", &["-sample", "4x1"]),
        (Sampling::Grey, "grey", &["-grayscale"]),
    ];
    for (sampling, tag, extra) in rows {
        let case = JpegCase {
            sampling,
            restart: Restart::None,
            width: 9,
            height: 7,
        };
        assert_eq!(case.id(), format!("jpeg-{tag}-r0-9x7"));
        assert_eq!(case.cjpeg_args(), [&["-quality", "90"], extra].concat());
        assert_eq!(case.twin_id(), None);
    }
}

#[test]
fn a_restart_case_names_its_twin_and_asks_for_markers() {
    for (restart, tag, interval) in [
        (Restart::EveryMcu, "rmcu", "1B"),
        (Restart::EveryRow, "rrow", "1"),
    ] {
        let case = JpegCase {
            sampling: Sampling::S420,
            restart,
            width: 17,
            height: 16,
        };
        assert_eq!(case.id(), format!("jpeg-420-{tag}-17x16"));
        assert_eq!(case.twin_id().as_deref(), Some("jpeg-420-r0-17x16"));
        assert!(case.cjpeg_args().ends_with(&["-restart", interval]));
    }
}

#[test]
fn every_gif_fill_is_in_the_id() {
    let id = |fill| GifCase::new(4, 2, 4, fill).id();
    assert_eq!(id(Fill::Noise), "gif-noise-4c-4x2");
    assert_eq!(id(Fill::Ramp), "gif-ramp-4c-4x2");
    assert_eq!(id(Fill::Solid), "gif-solid-4c-4x2");
    assert!(GIF_CASES.iter().all(|c| gif_source(*c).is_some()));
}

#[test]
fn a_gif_source_out_of_range_is_not_built() {
    let at = |width, height, colours| {
        gif_source(GifCase {
            width,
            height,
            colours,
            fill: Fill::Solid,
        })
    };
    assert!(at(MAX_SOURCE_SIDE, 1, 256).is_some());
    assert_eq!(at(0, 1, 2), None);
    assert_eq!(at(1, 0, 2), None);
    assert_eq!(at(MAX_SOURCE_SIDE + 1, 1, 2), None);
    assert_eq!(at(1, MAX_SOURCE_SIDE + 1, 2), None);
    assert_eq!(at(1, 1, 257), None);
}
