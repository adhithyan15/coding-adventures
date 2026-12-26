//! `bound decode_jpeg: heap <= 7 * max_pixels + 8388608` from
//! `code/specs/image-codec-jpeg.warrant`: the **peak** live heap while
//! decoding, measured by an allocator that remembers its high-water mark.
//!
//! This binary holds one test, so nothing else allocates during it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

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
fn peak_heap_stays_within_the_warrant_bound() {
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
}
