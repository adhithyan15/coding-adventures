//! Allocation failure (BR10 §4.3). Rust aborts when an ordinary allocation
//! fails; every buffer sized from the input is therefore reserved fallibly.
//!
//! This binary's allocator can be armed to refuse the n-th large request.
//! Refusing each one in turn reaches every such site: a site that allocates
//! infallibly would abort the test process, which is the failure signal.
//!
//! This binary holds one test, so nothing else allocates while it is armed.

#![allow(unsafe_code)] // only to refuse allocations
// Test code may panic and do plain arithmetic (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering::SeqCst};

use image_codec_jpeg::{decode_jpeg_inner, encode_jpeg_inner, JpegError};

/// Requests of at least this many bytes are counted. Everything smaller is
/// bounded by a constant (the largest, the per-component decoder state, is
/// under 3 KiB) and not by the input's claims.
const LARGE: usize = 4096;

/// Large requests still to grant before one is refused; negative: unarmed.
static GRANTS: AtomicIsize = AtomicIsize::new(-1);

/// The size of the request that was refused.
static REFUSED: AtomicUsize = AtomicUsize::new(0);

struct Refusing;

// SAFETY: a request is either refused with null, which `GlobalAlloc` allows,
// or forwarded unchanged to the system allocator.
unsafe impl GlobalAlloc for Refusing {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() >= LARGE && GRANTS.load(SeqCst) >= 0 && GRANTS.fetch_sub(1, SeqCst) == 0 {
            REFUSED.store(layout.size(), SeqCst);
            return std::ptr::null_mut();
        }
        System.alloc(layout)
    }
    // A growing buffer asks through here.
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if new_size >= LARGE && GRANTS.load(SeqCst) >= 0 && GRANTS.fetch_sub(1, SeqCst) == 0 {
            REFUSED.store(new_size, SeqCst);
            return std::ptr::null_mut();
        }
        System.realloc(pointer, layout, new_size)
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        System.dealloc(pointer, layout);
    }
}

#[global_allocator]
static ALLOCATOR: Refusing = Refusing;

/// Refuse the 1st large allocation, then the 2nd, and so on until the call
/// succeeds. Returns how many large allocations the call makes.
fn sites<T>(call: impl Fn() -> Result<T, JpegError>) -> usize {
    for n in 0..1000 {
        GRANTS.store(n, SeqCst);
        let result = call();
        GRANTS.store(-1, SeqCst);
        match result {
            Ok(_) => return usize::try_from(n).unwrap(),
            // The error names the size that was asked for.
            Err(JpegError::AllocationFailed { bytes }) => {
                assert_eq!(bytes, REFUSED.load(SeqCst));
            }
            Err(other) => panic!("{other}"),
        }
    }
    0 // not reached: the loop only leaves by returning
}

#[test]
fn cwe_789_every_refused_allocation_is_a_typed_error() {
    let (width, height) = (2048u32, 32u32);
    let rgba: Vec<u8> = (0..width * height * 4)
        .map(|i| i.wrapping_mul(2_654_435_761).to_le_bytes()[3])
        .collect();
    let file = encode_jpeg_inner(width, height, &rgba, 100).unwrap();

    // Negative control: unarmed, both calls succeed.
    assert!(decode_jpeg_inner(&file).is_ok());

    // Three sample planes, the output and the scratch rows.
    assert_eq!(sites(|| decode_jpeg_inner(&file)), 5);
    // The growing scan and the finished file.
    assert!(sites(|| encode_jpeg_inner(width, height, &rgba, 100)) > 5);
}
