//! CWE-400: what tokenizing may hold is bounded by the byte limit. One test,
//! because the allocator counts the whole binary.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used)]

#[path = "support/alloc.rs"]
mod alloc;

use coding_adventures_css_lexer::{try_tokenize_css, MAX_CSS_SOURCE_BYTES};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

#[test]
fn cwe_400_peak_heap_is_bounded_by_the_byte_limit() {
    // Over the byte limit: refused having allocated only the error.
    let large = " ".repeat(MAX_CSS_SOURCE_BYTES + 1);
    let (refused, peak, _) = alloc::measure(|| try_tokenize_css(&large).is_err());
    assert!(refused);
    assert!(peak < 4_096, "{peak}");
    // The densest accepted and refused inputs: one token a byte. The token
    // count is only checked once the list is built, so the byte limit is what
    // bounds the heap: under 400 bytes for each byte of source.
    for length in [262_144, MAX_CSS_SOURCE_BYTES] {
        let source = ";".repeat(length);
        let (_, peak, _) = alloc::measure(|| try_tokenize_css(&source).map(|tokens| tokens.len()));
        assert!(peak <= 400 * length, "{peak} bytes for {length}");
    }
}
