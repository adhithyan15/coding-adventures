//! CWE-789: a table sized by the input is asked for, and a refusal is a typed
//! error instead of an abort. One test, because the allocator is shared.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used)]

#[path = "support/alloc.rs"]
mod alloc;

use coding_adventures_css_parser::{try_create_css_parser, OUT_OF_MEMORY_MESSAGE};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

#[test]
fn cwe_789_a_refused_reservation_is_an_error_not_an_abort() {
    // The position table takes eight bytes a character, so it is by far the
    // largest request: 16 MiB, against 8 MiB for the lexer's characters.
    let source = format!("/*{}*/a{{}}", "x".repeat(2 * 1024 * 1024 - 16));
    let error = alloc::refusing(12 * 1024 * 1024, || try_create_css_parser(&source).err())
        .expect("the reservation is refused");
    assert_eq!(error.message, OUT_OF_MEMORY_MESSAGE);
    // Control: with the memory, the same sheet parses.
    assert!(try_create_css_parser(&source).unwrap().parse().is_ok());
}
