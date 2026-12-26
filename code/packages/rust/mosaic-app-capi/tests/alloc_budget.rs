//! # Allocation budgets for `mosaic-app-capi`
//!
//! The C ABI receives pointers and lengths from a native host. A call that
//! is refused at the boundary may build its diagnostic, and nothing else.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_app_capi::{bridge, MosaicBuffer, MosaicBytes, MosaicStatus};
use mosaic_app_runtime::{AppUpdate, Event, MosaicApp, Snapshot, StartContext};

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// The ABI functions are generic over an application; none is started here.
struct Never;

impl MosaicApp for Never {
    type Error = std::fmt::Error;

    fn start(&mut self, _context: StartContext) -> Result<AppUpdate, Self::Error> {
        Err(std::fmt::Error)
    }

    fn dispatch(&mut self, _event: Event) -> Result<AppUpdate, Self::Error> {
        Err(std::fmt::Error)
    }

    fn snapshot(&self) -> Result<Option<Snapshot>, Self::Error> {
        Err(std::fmt::Error)
    }

    fn restore(&mut self, _snapshot: Snapshot) -> Result<AppUpdate, Self::Error> {
        Err(std::fmt::Error)
    }
}

/// A dispatch on a null handle is refused with a diagnostic only, even
/// when the host claims an enormous input: the input is never read.
#[test]
fn a_null_handle_is_refused_without_reading_the_input() {
    let claimed = MosaicBytes {
        ptr: std::ptr::null(),
        len: usize::MAX,
    };
    let mut output = MosaicBuffer::empty();
    // SAFETY: a null handle is checked before any use, the input closure is
    // never run, and `output` is a valid, writable buffer slot.
    let (status, bytes) = allocated(|| unsafe {
        bridge::dispatch::<Never>(std::ptr::null_mut(), claimed, &mut output)
    });
    assert_eq!(status, MosaicStatus::InvalidArgument);
    // Measured 52 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 160, "{bytes} bytes");
    // SAFETY: a refused call leaves a live diagnostic of `len` bytes.
    let diagnostic = unsafe { std::slice::from_raw_parts(output.ptr, output.len) };
    assert!(String::from_utf8_lossy(diagnostic).contains("application handle is null"));
    // SAFETY: `output` was written by the call above and is freed once.
    unsafe { bridge::buffer_free(output) };
}

/// A create call with a null input pointer and a non-zero length is
/// refused before anything is copied from it.
#[test]
fn a_null_input_pointer_is_refused_within_budget() {
    let claimed = MosaicBytes {
        ptr: std::ptr::null(),
        len: usize::MAX,
    };
    let mut app = std::ptr::null_mut();
    let mut output = MosaicBuffer::empty();
    // SAFETY: both out-pointers are valid, and a null input pointer with a
    // non-zero length is checked before it is dereferenced.
    let (status, bytes) =
        allocated(|| unsafe { bridge::create(claimed, &mut app, &mut output, || Never) });
    assert_eq!(status, MosaicStatus::InvalidArgument);
    assert!(app.is_null());
    // Measured 84 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 256, "{bytes} bytes");
    // SAFETY: a refused call leaves a live diagnostic of `len` bytes.
    let diagnostic = unsafe { std::slice::from_raw_parts(output.ptr, output.len) };
    assert!(String::from_utf8_lossy(diagnostic).contains("input pointer is null"));
    // SAFETY: `output` was written by the call above and is freed once.
    unsafe { bridge::buffer_free(output) };
}
