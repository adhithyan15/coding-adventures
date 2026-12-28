//! # The batch size caps act before decoding (the PG-3 security review)
//!
//! `pgraph batch` reads a line of up to 64 MiB. A line whose document or
//! graph is over its cap must be answered from the *length* alone: decoding
//! the hex or copying the graph first would spend memory on bytes the
//! verifier is about to refuse. `src/batch.rs` checks that the answer is the
//! full path's; this file checks that the work is not done.
//!
//! It counts the bytes the calling thread allocates, with a test-only global
//! allocator, and compares `batch_line` with the JSON parse of the same line,
//! which `batch_line` cannot avoid (the line is JSON). Decoding the document
//! would add half the hex's length; the test allows a small fraction of that.
//!
//! The allocator needs `unsafe` (it implements `GlobalAlloc`). The library and
//! the `pgraph` binary forbid unsafe code; this test crate is separate.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use adj_provenance_graph::batch::{batch_line, from_hex};
use adj_provenance_graph::values::DefaultReader;
use adj_provenance_graph::{Limits, Schema};
use coding_adventures_bounded_json::parse_with_depth_limit;

thread_local! {
    /// Bytes allocated (and grown by realloc) on this thread. Const-initialised
    /// with no destructor, so reading it never allocates.
    static ALLOCATED: Cell<usize> = const { Cell::new(0) };
}

fn count(bytes: usize) {
    let _ = ALLOCATED.try_with(|a| a.set(a.get().saturating_add(bytes)));
}

/// `System`, plus a per-thread byte count.
struct Counting;

// SAFETY: every method forwards its arguments to `System` unchanged and
// returns its result; the only addition is `count`, which touches a
// const-initialised thread-local `Cell` and neither allocates nor panics.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(new_size.saturating_sub(layout.size()));
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// `f()` and the bytes this thread allocated while running it.
fn allocated<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = ALLOCATED.with(Cell::get);
    let out = f();
    (out, ALLOCATED.with(Cell::get) - before)
}

fn schema() -> Schema {
    Schema::from_json(
        br#"{"name":"t","types":{"Document":["document"]},"rels":{},"functional":[]}"#,
    )
    .unwrap()
}

/// `batch_line` on `line` allocates less than the line's own parse plus
/// `slack` bytes; returns its output.
fn within(line: &str, slack: usize) -> String {
    let (_, parse) = allocated(|| parse_with_depth_limit(line, 2).unwrap());
    let lim = Limits::default();
    let (out, total) = allocated(|| batch_line(line.as_bytes(), &schema(), &lim, &DefaultReader));
    assert!(
        total < parse + slack,
        "batch_line allocated {total} bytes; its JSON parse alone takes {parse}"
    );
    out
}

#[test]
fn an_oversize_document_is_not_decoded() {
    let lim = Limits::default();
    let hex = "00".repeat(lim.max_doc + 1);
    // The measure can see a decode: decoding this hex allocates at least half its length.
    let (_, decode) = allocated(|| from_hex(&hex).unwrap());
    assert!(decode > lim.max_doc);
    let out = within(
        &format!(r#"{{"doc_hex":"{hex}","atom":"c0","graph":"{{}}"}}"#),
        decode / 8,
    );
    assert!(
        out.contains("document over"),
        "{}",
        &out[..200.min(out.len())]
    );
}

#[test]
fn an_oversize_graph_is_neither_copied_nor_decoded() {
    let lim = Limits::default();
    let graph = format!("{{{}}}", " ".repeat(lim.max_bytes));
    let out = within(
        &format!(r#"{{"doc_hex":"","atom":"c0","graph":"{graph}"}}"#),
        lim.max_bytes / 8,
    );
    assert!(out.contains(r#""codes":["V8"]"#), "{out}");
    let hex: String = graph.bytes().map(|b| format!("{b:02x}")).collect();
    let out = within(
        &format!(r#"{{"doc_hex":"","atom":"c0","graph_hex":"{hex}"}}"#),
        lim.max_bytes / 8,
    );
    assert!(out.contains(r#""codes":["V8"]"#), "{out}");
}
