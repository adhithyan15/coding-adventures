//! CWE-400: heap use of the shipped HTML machine stays in proportion to the
//! input, on the shapes that cost it most.
//!
//! Before diagnostics were capped, `<`, `/`, `&#1` and NUL each cost 142 to
//! 287 bytes of heap per input byte. With the cap, what is left is what the
//! input really says: the tokens (`<` alone is one text token per byte).
//!
//! A counting allocator needs `unsafe` and applies to the whole test binary,
//! so this file holds one test and nothing else (BR10 §4.3).

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use coding_adventures_html_lexer::{create_html_lexer, TokenizerLimits};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every request is passed to `System` unchanged; the counters only
// observe the sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::SeqCst) + layout.size();
        PEAK.fetch_max(live, Ordering::SeqCst);
        // SAFETY: the caller's contract for `alloc` is `System`'s.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
        // SAFETY: `pointer` came from `System.alloc` with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The bound `state-machine-tokenizer.warrant` states.
const BYTES_PER_INPUT_BYTE: usize = 384;
const FIXED: usize = 2 * 1024 * 1024;

/// Peak heap bytes above the built lexer, with every token still queued.
fn peak(input: &str, limits: Option<TokenizerLimits>) -> usize {
    let mut lexer = create_html_lexer().expect("the machine builds");
    if let Some(limits) = limits {
        lexer = lexer.with_limits(limits);
    }
    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    lexer.push(input).expect("input is accepted");
    lexer.finish().expect("end of input is accepted");
    PEAK.load(Ordering::SeqCst) - before
}

#[test]
fn cwe_400_html_machine_heap_is_bounded_with_diagnostics_capped() {
    // One more than a power of two, so a token or attribute list has just
    // doubled and holds its old and new buffers at once: the worst case.
    const UNITS: usize = 65_537;
    let repeat = |unit: &str| unit.repeat(UNITS);
    // Shapes that report a diagnostic every byte or few.
    let diagnosing = [
        ("less-than", repeat("<")),
        ("solidus in a tag", format!("<a{}", repeat("/"))),
        ("unterminated numeric references", repeat("&#1")),
        ("nul", repeat("\0")),
    ];
    // Shapes that make as many tokens or attributes as they can.
    let distinct: String = (0..UNITS).map(|n| format!(" {n:x}")).collect();
    let tokens = [
        ("start tags", repeat("<a>")),
        ("end tags", repeat("</a>")),
        ("empty comments", repeat("<!>")),
        ("text between comments", repeat("a<!>")),
        ("distinct attributes", format!("<a{distinct}>")),
        ("tags with an attribute", repeat("<a b>")),
    ];
    let mut failed = Vec::new();
    for (name, input) in diagnosing.iter().chain(&tokens) {
        let used = peak(input, None);
        println!(
            "{name}: {used} bytes, {} per input byte",
            used / input.len()
        );
        if used > FIXED + BYTES_PER_INPUT_BYTE * input.len() {
            failed.push(*name);
        }
    }
    assert!(failed.is_empty(), "over the bound: {failed:?}");

    // Control: without the cap, every diagnosing shape keeps at least 100
    // bytes more per input byte.
    let uncapped = TokenizerLimits {
        max_diagnostics: usize::MAX,
        ..TokenizerLimits::default()
    };
    for (name, input) in &diagnosing {
        let (capped, used) = (peak(input, None), peak(input, Some(uncapped)));
        println!("{name}, uncapped: {} per input byte", used / input.len());
        assert!(used > capped + 100 * input.len(), "{name}: {capped} {used}");
    }
}
