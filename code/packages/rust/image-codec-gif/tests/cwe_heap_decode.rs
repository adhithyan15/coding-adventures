//! Decoder memory stays inside the Warrant's bound, and a refused file costs
//! almost nothing. This is its own binary, with one test, because it installs
//! a counting allocator.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::integer_division_remainder_used
)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use image_codec_gif::{try_decode_gif, try_encode_gif};
use pixel_container::PixelContainer;
use support::{codes, gif};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is forwarded unchanged to the system allocator; the
// counters do not touch the memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), SeqCst) + layout.size();
        PEAK.fetch_max(live, SeqCst);
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), SeqCst);
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn peak_of<T>(call: impl FnOnce() -> T) -> (T, usize) {
    let before = LIVE.load(SeqCst);
    PEAK.store(before, SeqCst);
    let out = call();
    (out, PEAK.load(SeqCst) - before)
}

#[test]
fn cwe_789_decoder_memory_follows_the_data_not_the_declaration() {
    // 16 million pixels declared, one delivered: only the delivered data and
    // the string table are allocated.
    let hostile = gif(4096, 4096, 2, &codes(&[4, 1, 5]));
    let (got, peak) = peak_of(|| try_decode_gif(&hostile));
    assert!(got.is_err());
    assert!(peak < 128 * 1024, "{peak}");

    // The largest image accepted stays inside the Warrant's heap bound.
    let pixels = PixelContainer {
        width: 4096,
        height: 4096,
        data: vec![255; 4096 * 4096 * 4],
    };
    let bytes = try_encode_gif(&pixels).unwrap();
    drop(pixels);
    let (got, peak) = peak_of(|| try_decode_gif(&bytes));
    assert!(got.is_ok());
    let bound = 134_217_728 + 4 * bytes.len() + 1_048_576;
    assert!(peak <= bound, "{peak} > {bound}");
}
