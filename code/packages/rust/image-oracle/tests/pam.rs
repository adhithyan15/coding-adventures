//! PAM as `pngtopam -alphapam` writes it, and the two things a sweep needs
//! from the runner: one case at a time, and a cap on prefixes.

// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::string_slice,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::unreachable,
    clippy::panic_in_result_fn
)]

mod support;

use std::cell::RefCell;

use image_oracle::pnm::{parse, PnmError};
use image_oracle::{
    check_case, CodecUnderTest, CommittedReference, Decoded, KnownList, Refusal, RunLimits,
};

fn pam(depth: &str, maxval: &str, kind: &str, raster: &[u8]) -> Vec<u8> {
    let mut out =
        format!("P7\nWIDTH 2\nHEIGHT 1\nDEPTH {depth}\nMAXVAL {maxval}\nTUPLTYPE {kind}\nENDHDR\n")
            .into_bytes();
    out.extend(raster);
    out
}

fn data(bytes: &[u8]) -> Result<Vec<u8>, PnmError> {
    parse(bytes, 16).map(|image| image.data)
}

#[test]
fn samples_of_any_depth_are_scaled_to_eight_bits() {
    let grey = pam("2", "1", "GRAYSCALE_ALPHA", &[0, 1, 1, 0]);
    assert_eq!(data(&grey), Ok(vec![0, 0, 0, 255, 255, 255, 255, 0]));
    let two = pam("2", "3", "GRAYSCALE_ALPHA", &[1, 3, 2, 3]);
    assert_eq!(data(&two), Ok(vec![85, 85, 85, 255, 170, 170, 170, 255]));
    let deep = pam(
        "4",
        "65535",
        "RGB_ALPHA",
        &[
            0x80, 0x80, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0x80, 0, 0x81, 1, 1, 0, 0,
        ],
    );
    assert_eq!(data(&deep), Ok(vec![128, 0, 255, 255, 0, 1, 1, 0]));
}

#[test]
fn every_way_a_pam_can_be_wrong_has_its_error() {
    let kind = "GRAYSCALE_ALPHA";
    for (bytes, error) in [
        (pam("3", "255", "RGB", &[0; 6]), PnmError::Header),
        (pam("2", "0", kind, &[0; 4]), PnmError::Maxval),
        (pam("2", "65536", kind, &[0; 4]), PnmError::Maxval),
        (pam("2", "1", kind, &[0, 1, 2, 0]), PnmError::Maxval),
        (pam("2", "255", "RGB_ALPHA", &[0; 4]), PnmError::Header),
        (pam("2", "255", kind, &[0; 3]), PnmError::Length),
        (pam("2", "65535", kind, &[0; 4]), PnmError::Length),
    ] {
        assert_eq!(data(&bytes), Err(error), "{bytes:?}");
    }
    let empty = b"P7\nWIDTH 0\nHEIGHT 1\nDEPTH 2\nMAXVAL 255\nTUPLTYPE GRAYSCALE_ALPHA\nENDHDR\n";
    assert_eq!(data(empty), Err(PnmError::Size));
    let whole = pam("2", "255", kind, &[1; 4]);
    assert_eq!(parse(&whole, 1).map(|_| ()), Err(PnmError::Size));
    for end in 0..whole.len() {
        assert!(data(&whole[..end]).is_err(), "{end}");
    }
}

/// Records every length it is asked to decode.
struct Lengths(RefCell<Vec<usize>>);

impl CodecUnderTest for Lengths {
    fn format(&self) -> gallery_corpus::Format {
        gallery_corpus::Format::Gif
    }

    fn decode(&self, bytes: &[u8]) -> Result<Decoded, Refusal> {
        self.0.borrow_mut().push(bytes.len());
        Err(Refusal::new("no"))
    }
}

#[test]
fn cwe_400_the_number_of_prefixes_is_capped_however_long_the_file_is() {
    let (store, manifest) = support::committed();
    let case = manifest
        .cases()
        .iter()
        .find(|c| c.format == gallery_corpus::Format::Gif && c.input.contains("noise-256c"))
        .unwrap();
    let tried = |max_prefixes| {
        let codec = Lengths(RefCell::new(Vec::new()));
        let outcomes = check_case(
            case,
            &manifest,
            &store,
            &[&codec],
            &CommittedReference::new(&store, 1 << 20, 1 << 24),
            &KnownList::default(),
            RunLimits {
                max_prefixes,
                ..RunLimits::default()
            },
        );
        assert_eq!(outcomes.len(), 3);
        assert!(outcomes.iter().all(|o| o.case == case.id));
        let count = codec.0.borrow().len();
        count
    };
    // One decode for the pixels, two for determinism, one whole file for M7.
    assert!(tried(10) <= 4 + 12);
    assert!(tried(usize::MAX) > 1000);
}
