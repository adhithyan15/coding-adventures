//! CWE-400: the heap a parse may hold is bounded by its token count. One test,
//! because the allocator counts the whole binary.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used)]

#[path = "support/alloc.rs"]
mod alloc;

use coding_adventures_css_lexer::try_tokenize_css;
use coding_adventures_css_parser::{parse_css_recovering, try_create_css_parser};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

#[test]
fn cwe_400_peak_heap_is_bounded_by_the_token_count() {
    for source in [
        ".a b{c:d}".repeat(2_000),
        format!("p{{{}}}", "a:b{}".repeat(2_000)),
        format!("{}{{}}", "a ".repeat(4_000)),
        format!("p{{a:{}}}", "f(x) ".repeat(2_000)),
    ] {
        let tokens = try_tokenize_css(&source).unwrap().len();
        let (parsed, peak, _) =
            alloc::measure(|| try_create_css_parser(&source).unwrap().parse().is_ok());
        assert!(parsed);
        // The memoizing parser holds at most this much per token.
        assert!(peak <= 4_096 * tokens, "{peak} bytes for {tokens} tokens");
    }
    // Error recovery holds no more, however much it drops.
    for source in [
        "%{}a{b:c}".repeat(2_000),
        format!("a{{{}}}", "b c;d:e;".repeat(2_000)),
        "a{".repeat(8_000),
        format!("a{{b:{}", "(".repeat(16_000)),
    ] {
        let tokens = source.len();
        let (parsed, peak, _) = alloc::measure(|| parse_css_recovering(&source).is_ok());
        assert!(parsed);
        assert!(peak <= 4_096 * tokens, "{peak} bytes for {tokens} tokens");
    }
    // A source over the byte limit is refused before anything is built.
    let large = " ".repeat(2 * 1024 * 1024 + 1);
    let (refused, peak, _) = alloc::measure(|| try_create_css_parser(&large).is_err());
    assert!(refused);
    assert!(peak < 4_096, "{peak}");
}
