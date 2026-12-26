//! Each row of the warrant, stated against the code by hand. No Warrant
//! harness generates these; if a row changes, change this file with it.
//! Warrant: `code/specs/image-oracle-process.warrant`.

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

use gallery_corpus::{Case, Format};
use image_oracle::{ReferenceDecoder, ReferenceError};
use image_oracle_process::{
    OracleReference, ProcessOutput, ProcessRequest, ProcessRunner, RunError, ToolLimits,
};

struct Absent;

impl ProcessRunner for Absent {
    fn run(&self, _: &ProcessRequest<'_>) -> Result<ProcessOutput, RunError> {
        Err(RunError::Spawn)
    }
}

#[test]
fn reference_rows() {
    let ask = |input: usize, width, height| {
        let case = Case {
            id: "c".into(),
            format: Format::Jpeg,
            input: "i".into(),
            input_sha256: String::new(),
            reference: "r".into(),
            reference_sha256: String::new(),
            width,
            height,
            supported: true,
            twin: None,
            validity: gallery_corpus::Validity::Known,
        };
        let oracle = OracleReference::new(Absent, ToolLimits::default());
        oracle.reference(&case, &vec![0; input]).unwrap_err()
    };
    let most = 1 << 24;
    assert_eq!(ask(most + 1, 1, 1), ReferenceError::Size);
    assert_eq!(ask(most, 1, 1), ReferenceError::Unavailable);
    assert_eq!(ask(0, 4096, 4097), ReferenceError::Size);
    assert_eq!(ask(0, 4096, 4096), ReferenceError::Unavailable);
    assert_eq!(ask(0, 65535, 65535), ReferenceError::Size);
}
