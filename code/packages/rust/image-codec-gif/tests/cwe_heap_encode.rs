//! The encoder's limits are the format's, not the decoder's budget, and its
//! working memory is a small multiple of the pixels it is handed.
//!
//! This is its own test binary because it installs a counting allocator.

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

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use image_codec_gif::{encode_gif, try_decode_gif, try_encode_gif, GifDecodeError, MAX_PIXELS};
use pixel_container::PixelContainer;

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

/// Peak heap the call needs on top of what is already live.
fn peak_of<T>(call: impl FnOnce() -> T) -> (T, usize) {
    let before = LIVE.load(SeqCst);
    PEAK.store(before, SeqCst);
    let out = call();
    (out, PEAK.load(SeqCst) - before)
}

/// `colors` distinct values in a scrambled order: hard on LZW, and above 256
/// hard on the quantizer too. Every fifth pixel is transparent if `holes`.
fn noise(width: u32, height: u32, colors: u32, holes: bool) -> PixelContainer {
    let mut pixels = PixelContainer::new(width, height);
    let mut state = 0x9E37_79B9u32;
    for (i, p) in pixels.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let v = state % colors;
        let alpha = if holes && i % 5 == 0 { 0 } else { 255 };
        *p = [v as u8, (v >> 8) as u8, (v >> 16) as u8, alpha];
    }
    pixels
}

/// One test, so that no other thread allocates while we measure.
#[test]
fn cwe_770_encoder_memory_follows_its_input_not_the_decoder_budget() {
    for (colors, holes) in [(2, false), (256, false), (1 << 24, false), (1 << 24, true)] {
        let pixels = noise(512, 512, colors, holes);
        let (bytes, peak) = peak_of(|| try_encode_gif(&pixels).unwrap());
        assert!(!bytes.is_empty());
        let bound = 3 * pixels.data.len() + 256 * 1024;
        assert!(peak <= bound, "{colors} colors: {peak} > {bound}");
    }

    // One row more than the decoder accepts: GIF can hold it, so it is
    // written (the older `encode_gif` callers always could), and only our
    // decoder declines to read it back.
    let (width, height) = (65281, 257);
    assert_eq!(width as usize * height as usize, MAX_PIXELS + 1);
    let pixels = noise(width, height, 2, false);
    let (bytes, peak) = peak_of(|| encode_gif(&pixels));
    assert!(peak <= 3 * pixels.data.len(), "{peak}");
    assert_eq!(&bytes[6..10], [1, 255, 1, 1]);
    assert_eq!(bytes.last(), Some(&0x3B));
    let error = GifDecodeError::TooManyPixels {
        width,
        height,
        limit: MAX_PIXELS,
    };
    assert_eq!(try_decode_gif(&bytes).unwrap_err(), error);
}
