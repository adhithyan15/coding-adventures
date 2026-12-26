//! Peak heap per input byte on a page built to raise a diagnostic per byte
//! (CWE-400, issue #23707). One test per binary: the allocator below counts
//! the whole process.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use coding_adventures_html_parser::{
    parse_html_with_diagnostics_and_options, HtmlParseOptions, HtmlParserLimits,
};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every request goes to `System` unchanged; this only counts sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        PEAK.fetch_max(live, Ordering::Relaxed);
        // SAFETY: the caller's contract is `System`'s.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: `pointer` came from `System.alloc` with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// The extra heap the parse needs at its worst, per byte of `source`.
fn peak_per_byte(source: &str, max_diagnostics: usize) -> usize {
    let options = HtmlParseOptions {
        limits: HtmlParserLimits {
            max_diagnostics,
            ..HtmlParserLimits::default()
        },
        ..HtmlParseOptions::default()
    };
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let output = parse_html_with_diagnostics_and_options(source, options).expect("parses");
    let peak = PEAK.load(Ordering::Relaxed);
    drop(output);
    peak.saturating_sub(before) / source.len()
}

#[test]
fn cwe_400_peak_heap_on_a_page_of_nul_bytes_is_bounded() {
    let source = "<body>".to_string() + &"\0".repeat(1 << 20);
    let bounded = peak_per_byte(&source, HtmlParserLimits::default().max_diagnostics);
    // The control: the same parse with the ceiling lifted.
    let unbounded = peak_per_byte(&source, usize::MAX);
    println!("peak heap per input byte: {bounded} bounded, {unbounded} unbounded");
    assert!(bounded <= 16, "{bounded} bytes of heap per input byte");
    assert!(unbounded >= 200, "the control shows {unbounded}");
}
