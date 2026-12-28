//! Peak heap per input byte on pages built to make the parser spend memory
//! out of proportion to their size: a diagnostic per byte (CWE-400, issue
//! #23707) and a copy of large attributes per block (CWE-776). The allocator
//! below counts the whole process, so the tests take turns.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use coding_adventures_html_parser::{
    parse_html_with_diagnostics_and_options, HtmlParseOptions, HtmlParserLimits,
};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

/// Held by a test while it measures.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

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

/// The extra heap, in bytes, the parse of `source` needs at its worst. The
/// caller holds [`ONE_AT_A_TIME`].
fn peak_bytes(source: &str, limits: HtmlParserLimits) -> usize {
    let options = HtmlParseOptions {
        limits,
        ..HtmlParseOptions::default()
    };
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let output = parse_html_with_diagnostics_and_options(source, options).expect("parses");
    let peak = PEAK.load(Ordering::Relaxed);
    drop(output);
    peak.saturating_sub(before)
}

#[test]
fn cwe_400_peak_heap_on_a_page_of_nul_bytes_is_bounded() {
    let _turn = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let source = "<body>".to_string() + &"\0".repeat(1 << 20);
    let bounded = peak_bytes(&source, HtmlParserLimits::default()) / source.len();
    // The control: the same parse with the ceiling lifted.
    let unbounded = peak_bytes(
        &source,
        HtmlParserLimits {
            max_diagnostics: usize::MAX,
            ..HtmlParserLimits::default()
        },
    ) / source.len();
    println!("peak heap per input byte: {bounded} bounded, {unbounded} unbounded");
    assert!(bounded <= 16, "{bounded} bytes of heap per input byte");
    assert!(unbounded >= 200, "the control shows {unbounded}");
}

/// Open `count` formatting elements that each carry a large attribute.
fn large_formatting(count: usize) -> String {
    (0..count)
        .map(|index| format!("<b id={index}{}>", "a".repeat(8_000)))
        .collect()
}

/// One large `<option>`, shown again by every `<selectedcontent>`.
fn selected_content() -> String {
    format!(
        "<select><option selected>{}</option>{}</select>",
        "<i></i>".repeat(2_000),
        "<selectedcontent></selectedcontent>".repeat(2_000)
    )
}

/// Each way the parser copies an element, made to run once per few bytes of
/// input: reconstruction after a closed paragraph, foster parenting of text
/// around a table, and `<selectedcontent>`.
#[test]
fn cwe_776_copies_of_large_attributes_do_not_multiply_the_heap() {
    let _turn = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let reconstructed = format!("<p>{}{}", large_formatting(32), "</p><p>x".repeat(200));
    let fostered = format!(
        "<table>{}{}",
        large_formatting(16),
        "x<tr></tr>".repeat(1000)
    );
    for source in [reconstructed, fostered, selected_content()] {
        let bounded = peak_bytes(&source, HtmlParserLimits::default());
        // The control: the same parse with the budget lifted.
        let unbounded = peak_bytes(
            &source,
            HtmlParserLimits {
                max_copy_bytes: usize::MAX,
                ..HtmlParserLimits::default()
            },
        );
        println!(
            "{} input bytes: peak {bounded} bounded, {unbounded} unbounded",
            source.len()
        );
        // The default budget is 8 MiB.
        assert!(bounded <= 24 << 20, "{bounded} bytes of heap");
        assert!(unbounded >= 40 << 20, "the control shows {unbounded}");
    }
}
