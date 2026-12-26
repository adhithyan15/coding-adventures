//! An allocator that refuses large requests, as a machine out of memory does.
//! The decoder must answer with a typed error; an infallible allocation on the
//! way would abort this binary. One test, its own binary (BR10 §4.3).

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

use image_codec_gif::{
    encode_gif, try_decode_gif, try_encode_gif, GifDecodeError, GifEncodeError,
};
use pixel_container::PixelContainer;
use support::{file, gif, pack, Rng};

struct Refusing;

/// Requests above this many bytes return null.
static CEILING: AtomicUsize = AtomicUsize::new(usize::MAX);

// SAFETY: a request is either refused with null, which the contract allows,
// or forwarded unchanged to the system allocator.
unsafe impl GlobalAlloc for Refusing {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() > CEILING.load(SeqCst) {
            return std::ptr::null_mut();
        }
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: Refusing = Refusing;

fn under<T>(ceiling: usize, call: impl FnOnce() -> T) -> T {
    CEILING.store(ceiling, SeqCst);
    let out = call();
    CEILING.store(usize::MAX, SeqCst);
    out
}

#[test]
fn cwe_789_a_refused_allocation_is_a_typed_error() {
    const CEILING_BYTES: usize = 100_000;
    // A large canvas around a tiny frame: the canvas is refused.
    let canvas = file((1024, 1024), (0, 0), (1, 1), &[4, 1, 5]);
    // A large flat image: the index buffer is refused while it grows.
    let flat = try_encode_gif(&PixelContainer::new(1024, 1024)).unwrap();
    // A large compressed body: collecting it is refused.
    let mut rng = Rng::new(1);
    let mut body = pack(&[(256, 9)]);
    body.extend((0..400_000).map(|_| rng.below(256) as u8));
    let long = gif(16, 16, 8, &body);
    for bytes in [canvas, flat, long] {
        let got = under(CEILING_BYTES, || try_decode_gif(&bytes).map(|i| i.width));
        assert!(
            matches!(got, Err(GifDecodeError::OutOfMemory { .. })),
            "{got:?}"
        );
    }
    // The encoder, too. An opaque image: its index buffer is refused.
    let flat = PixelContainer::new(1024, 1024);
    // More than 256 colors: the quantizer's copy of the pixels is refused,
    // though the index buffer would fit.
    let mut colorful = PixelContainer::new(200, 200);
    colorful.data.iter_mut().for_each(|b| *b = rng.below(256) as u8 | 0x80);
    // Noise in 256 colors: the indices fit and the compressed stream, longer
    // than they are, does not.
    let mut noise = PixelContainer::new(300, 300);
    for (n, pixel) in noise.data.chunks_mut(4).enumerate() {
        let v = if n < 256 { n as u8 } else { rng.below(256) as u8 };
        pixel.copy_from_slice(&[v, v, v, 255]);
    }
    for image in [flat, colorful, noise] {
        let got = under(CEILING_BYTES, || try_encode_gif(&image).map(|b| b.len()));
        assert!(
            matches!(got, Err(GifEncodeError::OutOfMemory { .. })),
            "{}x{}: {got:?}",
            image.width,
            image.height
        );
        assert!(under(CEILING_BYTES, || encode_gif(&image)).is_empty());
        assert!(try_encode_gif(&image).is_ok());
    }
    // Every ceiling on the way up ends in bytes or a typed error, never an
    // abort, whichever buffer it is that does not fit.
    // Small, because the image is encoded once per ceiling.
    let mut image = PixelContainer::new(96, 96);
    image.data.iter_mut().for_each(|b| *b = rng.below(256) as u8 | 0x80);
    let mut outcomes = [0, 0];
    for ceiling in (12_000..80_000).step_by(500) {
        match under(ceiling, || try_encode_gif(&image).map(|b| b.len())) {
            Ok(_) => outcomes[0] += 1,
            Err(GifEncodeError::OutOfMemory { .. }) => outcomes[1] += 1,
            Err(other) => panic!("{ceiling}: {other}"),
        }
    }
    assert!(outcomes[0] > 0 && outcomes[1] > 0, "{outcomes:?}");
    // The decoder is as usable afterwards as before.
    let small = file((1, 1), (0, 0), (1, 1), &[4, 1, 5]);
    assert!(under(CEILING_BYTES, || try_decode_gif(&small).is_ok()));
}
