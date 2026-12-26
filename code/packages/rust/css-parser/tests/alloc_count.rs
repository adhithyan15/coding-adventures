//! CWE-407: the work of a parse grows linearly. Steps are counted as
//! allocation requests, which the parser makes for every node it tries, kept
//! or backtracked. One test, because the allocator counts the whole binary.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used)]

#[path = "support/alloc.rs"]
mod alloc;

use coding_adventures_css_parser::{parse_css_recovering, try_create_css_parser};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

#[test]
fn cwe_407_doubling_the_input_at_most_doubles_the_work() {
    type Shape = fn(usize) -> String;
    let shapes: [(&str, Shape); 6] = [
        ("rules", |n| ".a b{c:d}".repeat(n)),
        // Each item is tried as a declaration and then as a nested rule.
        ("nested", |n| format!("p{{{}}}", "a:b{}".repeat(n))),
        ("compounds", |n| format!("{}{{}}", "a ".repeat(n))),
        ("pseudo", |n| format!("p{{a{}{{}}}}", ":b".repeat(n))),
        ("refused late", |n| format!("p{{{}", "a:b;".repeat(n))),
        ("comments", |n| format!("{}{{}}", "a/**/.b ".repeat(n))),
    ];
    for (name, shape) in shapes {
        let steps = |n: usize| {
            let source = shape(n);
            alloc::measure(|| {
                let _ = try_create_css_parser(&source).unwrap().parse();
            })
            .2
        };
        let (small, large) = (steps(500), steps(1_000));
        assert!(2 * large <= 5 * small, "{name}: {small} then {large}");
    }

    // Error recovery: each shape is refused by the strict parser and walked.
    let broken: [(&str, Shape); 6] = [
        ("bad rules", |n| "%{}a{b:c}".repeat(n)),
        ("bad declarations", |n| format!("a{{{}}}", "b c;d:e;".repeat(n))),
        ("unclosed blocks", |n| "a{".repeat(n)),
        ("unclosed brackets", |n| format!("a{{b:{}", "([x".repeat(n))),
        ("strays", |n| "}]);".repeat(n)),
        ("lexing", |n| "a{b:$\"x\n}".repeat(n)),
    ];
    for (name, shape) in broken {
        let steps = |n: usize| {
            let source = shape(n);
            alloc::measure(|| {
                let _ = parse_css_recovering(&source).unwrap();
            })
            .2
        };
        let (small, large) = (steps(500), steps(1_000));
        assert!(2 * large <= 5 * small, "{name}: {small} then {large}");
    }
}
