//! # `parse` on damaged manifests is total and bounded
//!
//! A seeded mutation campaign over real manifest shapes. For every input:
//! `parse` returns (no panic), its error message and debug form are at most
//! 1024 bytes with nothing invisible raw, it
//! finishes within a second, and it allocates under a stated budget. The
//! input is never printed: it is arbitrary bytes.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use mosaic_package_manifest::parse;
use std::time::{Duration, Instant};

coding_adventures_test_bootstrap::install_counting_allocator!();

const ITERATIONS: usize = 20_000;
const MAX_INPUT: usize = 4096;
/// Total bytes one parse of at most `MAX_INPUT` may ask the allocator for.
/// Peak use is no more than the total.
const ALLOCATION_BUDGET: u64 = 16 * 1024 * 1024;

/// Any control character, newline and tab included, and the invisible
/// characters most able to reorder or split a line.
fn unsafe_to_print(text: &str) -> bool {
    text.chars().any(|c| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    })
}

#[test]
fn fuzz_parse_is_total_and_bounded() {
    let corpus: Vec<Vec<u8>> = [
        "[package]\nname = \"a\"\nversion = \"0.1.0\"\ndescription = \"d\"\nlicense = \"MIT\"\n\
         [components]\nexports = [\"A\"]\n[dependencies]\nb = \"=1.0.0\"\n[kernel]\nversion = \"1\"\n",
        "[app]\ndisplay-name = \"T\"\n[[app.layouts]]\nvariant = \"compact\"\n\
         size-class = \"compact\"\n",
        "[host_effects]\nhandlers = [{ backend = \"qt\", install = \"f\", kinds = [\"a.b\"] }]\n\
         files = [{ backend = \"qt\", source = \"a\", target = \"a\" }]\n",
        "[host_assets]\nfiles = [{ backend = \"*\", source = \"a\", target = \"a\" }]\n\
         [styles]\ntoken_palette = \"t.json\"\nversion = 2\n",
        "kernel = [\"1\"]\n[[package]]\n[dependancies]\n",
        // A duplicate key holding newlines, which the reader prints decoded.
        "[t]\n\"a\\n\\tb\" = 1\n\"a\\n\\tb\" = 2\n",
        // Dotted keys: each dot is a table, with no bracket to count.
        "[a.a.a.a]\na.a.a.a = { a.a.a.a = { a.a.a.a = 1 } }\n",
        "[[a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a]]\n\
         a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a = 1\n",
        "[dependencies]\nx = { a.a.a.a.a.a.a.a.a.a.a.a = { a.a.a.a.a.a.a.a.a.a.a.a = 1 } }\n",
    ]
    .iter()
    .map(|seed| seed.as_bytes().to_vec())
    .collect();

    // Warm the once-compiled patterns so their cost is not charged to a case.
    let _ = parse(std::str::from_utf8(&corpus[0]).unwrap());
    let options = FuzzOptions {
        max_iterations: ITERATIONS,
        seed: 0x6d61_6e69,
        max_input_len: MAX_INPUT,
        ..FuzzOptions::default()
    };
    let report = fuzz_target(&corpus, &options, |input, coverage| {
        // `parse` takes text; a damaged file that is not UTF-8 is covered
        // by the `parse_path` fault test.
        let source = String::from_utf8_lossy(input);
        let started = Instant::now();
        let (outcome, allocated) = measure(|| {
            std::panic::catch_unwind(|| {
                parse(&source).map_err(|error| (error.to_string(), format!("{error:?}")))
            })
        });
        let allocated = allocated.expect("the counting allocator is installed");
        if started.elapsed() > Duration::from_secs(1) {
            return FuzzOutcome::Timeout;
        }
        if allocated.bytes_allocated > ALLOCATION_BUDGET {
            return FuzzOutcome::Oom;
        }
        let crash = |kind: &str| FuzzOutcome::Crash {
            kind: kind.into(),
            frames: Vec::new(),
        };
        match outcome {
            Err(_) => crash("panic"),
            Ok(Err((message, debug))) if message.len() > 1024 || debug.len() > 1024 => {
                crash("unbounded message")
            }
            Ok(Err((message, debug))) if unsafe_to_print(&message) || unsafe_to_print(&debug) => {
                crash("raw invisible character")
            }
            Ok(result) => {
                // Distinct message openings stand in for coverage edges, so
                // inputs reaching new refusals are kept and mutated further.
                let shape = result.err().map(|(message, _)| message).unwrap_or_default();
                let edge = shape.bytes().take(48).fold(0usize, |h, b| {
                    h.wrapping_mul(31).wrapping_add(usize::from(b))
                });
                coverage.record_edge(edge % 4096);
                FuzzOutcome::Pass
            }
        }
    });
    assert_eq!(report.iterations, ITERATIONS);
    assert!(
        report.is_clean(),
        "crashes: {:?}, timeouts: {}, over budget: {}",
        report.crashes.iter().map(|c| &c.kind).collect::<Vec<_>>(),
        report.timeouts,
        report.ooms
    );
}
