//! Resource faults: a small stack and a measured allocation ceiling.

mod common;

use coding_adventures_test_bootstrap::counting_alloc;
use mosaic_host_vectors::parse::{parse, MAX_BYTES};

coding_adventures_test_bootstrap::install_counting_allocator!();

/// The largest inputs the parser accepts for reading, of the shapes that make
/// the most values per byte.
fn worst_cases() -> Vec<String> {
    let fill = |open: &str, item: &str, close: &str| {
        let count = (MAX_BYTES - open.len() - close.len()) / (item.len() + 1);
        format!("{open}{}{close}", vec![item; count].join(","))
    };
    vec![
        fill("[", "1", "]"),
        fill("[", "[]", "]"),
        fill("[", "\"\"", "]"),
        fill("{", "\"a\":1", "}"),
        "[".repeat(MAX_BYTES),
        "{\"a\":".repeat(MAX_BYTES / 5),
        format!("\"{}\"", "x".repeat(MAX_BYTES - 2)),
    ]
}

#[test]
fn worst_case_inputs_are_refused_on_a_small_stack() {
    let cases = worst_cases();
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(move || {
            for case in &cases {
                assert!(parse(case.as_bytes()).is_err());
            }
            for (_, source) in mosaic_host_vectors::corpus::COUNTER {
                assert!(parse(source.as_bytes()).is_ok());
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn parsing_allocates_within_budget() {
    assert!(counting_alloc::is_installed(), "allocator not installed");
    // Total bytes requested is an upper bound on the peak.
    const BUDGET: u64 = 8 * 1024 * 1024;
    let mut worst = 0;
    for case in worst_cases() {
        let (_, stats) = counting_alloc::measure(|| parse(case.as_bytes()).is_err());
        worst = worst.max(stats.unwrap().bytes_allocated);
    }
    assert!(worst > 0 && worst < BUDGET, "allocated {worst} bytes");
    // An oversized file is refused before anything is built from it.
    let huge = vec![b'['; 8 * MAX_BYTES];
    let (_, stats) = counting_alloc::measure(|| parse(&huge).is_err());
    assert!(
        stats.unwrap().bytes_allocated < 64,
        "{} bytes",
        stats.unwrap().bytes_allocated
    );
}
