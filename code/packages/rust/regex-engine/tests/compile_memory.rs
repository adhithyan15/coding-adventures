//! # Compiling a pattern has a memory ceiling
//!
//! `re:` search patterns are typed by users, so no short pattern may make
//! compilation take hundreds of megabytes. These tests measure the **peak heap**
//! a compile uses, with an allocator that keeps count.
//!
//! ## How the measurement works
//!
//! Rust lets a program name its own global allocator. Ours hands every request
//! to the system allocator and adds or subtracts the size from a running total,
//! remembering the highest total seen:
//!
//! ```text
//!   alloc 100  ->  live 100, peak 100
//!   alloc  50  ->  live 150, peak 150
//!   free  100  ->  live  50, peak 150
//! ```
//!
//! The total is shared by every thread in the process, so this file holds a
//! **single** `#[test]`: a second one running beside it would be counted too.
//! (The `unsafe` is only the allocator interface; the engine itself forbids it.)

use regex_engine::Regex;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is forwarded unchanged to `System`; only counters are added.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            let live = LIVE.fetch_add(layout.size(), SeqCst) + layout.size();
            PEAK.fetch_max(live, SeqCst);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
        LIVE.fetch_sub(layout.size(), SeqCst);
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const MIB: usize = 1 << 20;

/// Compile `pattern`; return the result and the most heap it held at once.
fn measured(pattern: &str) -> (Result<Regex, regex_engine::Error>, usize) {
    let before = LIVE.load(SeqCst);
    PEAK.store(before, SeqCst);
    let result = Regex::new(pattern);
    let peak = PEAK.load(SeqCst) - before;
    (result, peak)
}

#[test]
fn compile_memory_stays_under_documented_bounds() {
    // Repeated classes: one table, however many instructions use it. Copying the
    // table into each took about 600 MB for the first of these; 16 MiB is room
    // for 200,000 instructions and no room for that.
    for (pattern, yes, no) in [
        (r"\p{Alphabetic}{100000}", "é", "1"),
        (r"(?i:\p{Alphabetic}{100000})", "é", "1"),
        (r"x(?i:\p{Alphabetic}{50000}|\p{Mark}{50000})", "é", "1"),
        (r"[\P{M}]{5000}", "a", "\u{301}"),
        (r"(?:\p{Alphabetic}{100}){1000}", "é", "1"),
    ] {
        let (regex, peak) = measured(pattern);
        eprintln!("{pattern}: peak {peak} bytes");
        let regex = regex.unwrap_or_else(|error| panic!("{pattern}: {error}"));
        assert!(peak < 16 * MIB, "{pattern}: peak {peak}");

        // Every copy still matches as its own class: a long enough run matches,
        // and one wrong character in it does not.
        let count = if pattern.contains("5000}") {
            5_000
        } else {
            100_000
        };
        let prefix = if pattern.starts_with('x') { "x" } else { "" };
        let good = format!("{prefix}{}", yes.repeat(count));
        let mut bad = format!("{prefix}{}", yes.repeat(count - 1));
        bad.push_str(no);
        // The Pike VM is pattern x text, so only the smallest one is matched at
        // full length; the others are checked not to match a short run.
        if count == 5_000 {
            assert!(regex.is_match(&good), "{pattern}");
            assert!(!regex.is_match(&bad), "{pattern}");
        } else {
            assert!(!regex.is_match(&format!("{prefix}{yes}{yes}")), "{pattern}");
        }
    }

    // Many class atoms *written out* each own a table, so they are capped.
    let many = r"\w".repeat(32_768);
    let (result, peak) = measured(&many);
    eprintln!("32768 x \\w: peak {peak} bytes");
    assert_eq!(
        result.unwrap_err().0,
        "regex parse error: compiled program too large (> 4194304 character-class ranges)"
    );
    assert!(peak < 80 * MIB, "peak {peak}");

    // Ten tables merged into one class must not keep room for ten.
    let merged = format!("[{}]", r"\w".repeat(10)).repeat(2_900);
    let (result, peak) = measured(&merged);
    eprintln!("2900 x [\\w x10]: peak {peak} bytes");
    assert!(result.is_ok());
    assert!(peak < 80 * MIB, "peak {peak}");

    // One 64 KiB class of tables: merged as it is read, not only at the end.
    for item in [r"\w", r"\W", r"\P{M}"] {
        let one = format!("(?i)[{}]", item.repeat(65_000 / item.len()));
        let (result, peak) = measured(&one);
        eprintln!("[{item} x many]: peak {peak} bytes");
        assert!(result.is_ok(), "{item}");
        assert!(peak < 16 * MIB, "{item}: peak {peak}");
    }

    // The worst that is still accepted: just under the range limit, repeated up
    // to the instruction limit.
    let widest = format!(
        "(?:{}){{90}}",
        r"[\p{Alphabetic}\p{Mark}\p{Nd}_]".repeat(2_100)
    );
    let (result, peak) = measured(&widest);
    eprintln!("2100 glob atoms x 90: peak {peak} bytes");
    assert!(result.is_ok());
    assert!(peak < 96 * MIB, "peak {peak}");
}
