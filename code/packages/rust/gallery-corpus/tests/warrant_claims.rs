//! Each row of the warrant, stated against the code by hand. No Warrant
//! harness generates these; if a row changes, change this file with it.
//! Warrant: `code/specs/gallery-corpus.warrant`.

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

use gallery_corpus::gif::{assemble, AssembleError};
use gallery_corpus::{check_name, StoreError};

#[test]
fn check_name_rows() {
    assert_eq!(check_name("a.jpg"), Ok(()));
    for refused in ["..", "/a", ""] {
        assert_eq!(check_name(refused), Err(StoreError::BadName), "{refused}");
    }
    assert_eq!(check_name(&"a".repeat(200)), Ok(()));
    assert_eq!(check_name(&"a".repeat(201)), Err(StoreError::BadName));
}

#[test]
fn assemble_rows() {
    let two = [[0; 3], [255; 3]];
    assert_eq!(assemble(0, 1, &two, &[]), Err(AssembleError::Empty));
    assert_eq!(assemble(1, 0, &two, &[]), Err(AssembleError::Empty));
    for colours in [0, 1, 257] {
        let palette = vec![[0; 3]; colours];
        assert_eq!(assemble(1, 1, &palette, &[0]), Err(AssembleError::Palette));
    }
    for indices in [&[][..], &[0, 0]] {
        assert_eq!(assemble(1, 1, &two, indices), Err(AssembleError::Length));
    }
    assert_eq!(assemble(1, 1, &two, &[2]), Err(AssembleError::Index));
}
