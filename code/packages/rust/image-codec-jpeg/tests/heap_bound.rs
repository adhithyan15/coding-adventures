//! `bound decode_jpeg: heap <= 7 * max_pixels + 8388608` from
//! `code/specs/image-codec-jpeg.warrant`: the **peak** live heap while
//! decoding, measured by an allocator that remembers its high-water mark.
//!
//! This binary holds one test, so nothing else allocates during it.

// Test code may panic and do plain arithmetic (BR10 §3.9).
#![allow(unsafe_code)] // only to measure the heap
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::integer_division_remainder_used
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use coding_adventures_test_bootstrap::prng::SplitMix64;

use image_codec_jpeg::{decode_jpeg_with_limits, encode_jpeg_inner, DecodeLimits};

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Peak;

// SAFETY: every call is forwarded unchanged to the system allocator; the
// counters do not touch the memory.
unsafe impl GlobalAlloc for Peak {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), SeqCst) + layout.size();
        PEAK.fetch_max(live, SeqCst);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), SeqCst);
        System.dealloc(pointer, layout);
    }
}

#[global_allocator]
static ALLOCATOR: Peak = Peak;

#[test]
fn cwe_789_peak_heap_stays_within_the_warrant_bounds() {
    // Square and thin frames; the thin ones pay the most padding.
    for (width, height) in [(512u32, 512u32), (8192, 1), (1, 8192), (1, 1)] {
        let rgba = vec![90u8; (width * height * 4) as usize];
        let file = encode_jpeg_inner(width, height, &rgba, 90).unwrap();
        let max_pixels = (width * height) as usize;
        let limits = DecodeLimits {
            max_pixels,
            ..DecodeLimits::default()
        };
        let before = LIVE.load(SeqCst);
        PEAK.store(before, SeqCst);
        let image = decode_jpeg_with_limits(&file, &limits).unwrap();
        let peak = PEAK.load(SeqCst) - before;
        assert_eq!(image.data.len(), rgba.len());
        let bound = 7 * max_pixels + 8_388_608;
        assert!(
            peak >= rgba.len() && peak <= bound,
            "{width}x{height}: {peak}"
        );
    }

    // `bound encode_jpeg: heap <= 40 * len(rgba) + 65536`, on noise at
    // quality 100: strips pad to eight times their size and compress worst.
    let mut rng = SplitMix64::new(400);
    let random: Vec<(u32, u32)> = (0..40)
        .map(|_| (1 + rng.bounded(300) as u32, 1 + rng.bounded(20) as u32))
        .collect();
    for (width, height) in [(1, 1), (8192, 1), (1, 8192), (512, 512)]
        .into_iter()
        .chain(random)
    {
        let rgba: Vec<u8> = (0..width * height * 4)
            .map(|_| rng.next_u64() as u8)
            .collect();
        let before = LIVE.load(SeqCst);
        PEAK.store(before, SeqCst);
        let file = encode_jpeg_inner(width, height, &rgba, 100).unwrap();
        let peak = PEAK.load(SeqCst) - before;
        assert!(
            peak <= 40 * rgba.len() + 65536 && !file.is_empty(),
            "{width}x{height}: {peak}"
        );
    }
}
