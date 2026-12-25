//! # Bounded conversion of JavaScript values
//!
//! A JavaScript array's `length` is just a number the caller chose.
//! `new Array(2**32 - 1)` costs JavaScript nothing, but
//! `Vec::with_capacity` on that number asks Rust for about 96 GB, and a failed
//! infallible allocation **aborts the process** (CWE-770).
//!
//! So lengths coming from JavaScript follow three rules:
//!
//! 1. Refuse a length above a cap *before* allocating anything.
//! 2. Never reserve more than [`MAX_INITIAL_RESERVE`] on the strength of a
//!    claimed length.  The vector grows as real elements arrive.
//! 3. Reserve with `try_reserve`, so that running out of memory is an error we
//!    can report.
//!
//! This module has no N-API calls in it.  The FFI wrappers in `lib.rs` supply
//! the elements, which lets the tests in `tests/bounded.rs` supply fake ones
//! (and fake allocation failures) without a running Node.js.

/// The default cap on a JavaScript array converted to a `Vec`: 2^20.
///
/// Far above real use (package graphs have thousands of names, tensor calls a
/// handful of buffers) and far below anything that could exhaust memory just by
/// being iterated.
pub const MAX_JS_ARRAY_LEN: u32 = 1 << 20;

/// The most elements reserved before any has been seen.
pub const MAX_INITIAL_RESERVE: usize = 4096;

/// Why a conversion was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundedError<E> {
    /// The claimed length is over the cap.
    TooLong { len: u32, max: u32 },
    /// The allocator said no.
    OutOfMemory,
    /// Reading an element failed.
    Element(E),
}

/// The allocation seam: production uses [`try_reserve`].
pub fn try_reserve<T>(vec: &mut Vec<T>, additional: usize) -> bool {
    vec.try_reserve(additional).is_ok()
}

/// Read `len` elements into a `Vec`, under the three rules above.
///
/// `item(i)` returns `Ok(None)` to leave element `i` out, or `Err` to stop.
/// `reserve` makes room and reports whether it could.
pub fn collect_bounded<T, E>(
    len: u32,
    max: u32,
    mut reserve: impl FnMut(&mut Vec<T>, usize) -> bool,
    mut item: impl FnMut(u32) -> Result<Option<T>, E>,
) -> Result<Vec<T>, BoundedError<E>> {
    if len > max {
        return Err(BoundedError::TooLong { len, max });
    }
    let mut out = Vec::new();
    if !reserve(&mut out, (len as usize).min(MAX_INITIAL_RESERVE)) {
        return Err(BoundedError::OutOfMemory);
    }
    for i in 0..len {
        if let Some(value) = item(i).map_err(BoundedError::Element)? {
            // Grow before pushing, so `push` itself never allocates.
            if out.len() == out.capacity() && !reserve(&mut out, 1) {
                return Err(BoundedError::OutOfMemory);
            }
            out.push(value);
        }
    }
    Ok(out)
}

/// A zeroed buffer for a string of `len` bytes plus the NUL that
/// `napi_get_value_string_utf8` writes.
///
/// `None` if `len + 1` overflows (CWE-190) or cannot be allocated.
pub fn string_buffer(len: usize) -> Option<Vec<u8>> {
    let size = len.checked_add(1)?;
    let mut buf = Vec::new();
    buf.try_reserve_exact(size).ok()?;
    buf.resize(size, 0);
    Some(buf)
}

/// A JavaScript number as an integer in `min..=max`.
///
/// `napi_get_value_int32` turns `NaN` into 0 and wraps `2**32 + 1` to 1
/// (CWE-20, CWE-190).  Read a double and use this instead.
pub fn integer_in_range(value: f64, min: u32, max: u32) -> Option<u32> {
    // NaN and the infinities fail the `fract` or range test.
    (value.fract() == 0.0 && value >= f64::from(min) && value <= f64::from(max))
        .then_some(value as u32)
}
