//! # `daw-studio-ffi` — Confined C-ABI Boundary for `daw-studio-engine` (`DAW07`)
//!
//! ## Literate Architecture & Memory Safety Model
//!
//! `daw-studio-ffi` exposes an opaque handle (`DawStudioHandle`) and 8 C-ABI entry
//! points over the pure `#![forbid(unsafe_code)]` multi-track DAW engine
//! [`daw_studio_engine::StudioSession`]. Every `unsafe` block in this crate is
//! strictly confined inside those 8 `extern "C"` boundary functions:
//!
//! ```text
//!   C / Foreign Host                     daw-studio-ffi (C ABI)                 daw-studio-engine
//!   ----------------                     ----------------------                 -----------------
//!   daw_studio_create  --[out_handle]--> align + null + catch_unwind ---------> StudioSession::new
//!   daw_studio_load_json --[ptr, len]--> bounds + wrap + UTF-8 + no-NUL ------> load_project_json
//!   daw_studio_save_json --[out_ptr,len]-> out-alias check + Box::into_raw ---> to_project_json
//!   daw_studio_render_stereo -[L, R, N]-> frames + wrap + overlap check ------> render_block
//!   daw_studio_bounce_wav --[secs, out]-> out-alias check + Box::into_raw ----> bounce_wav_bytes
//!   daw_studio_last_error --[buf, cap]--> thread-local UTF-8 + NUL copy
//!   daw_studio_free_bytes --[ptr, len]--> volatile-zero + SeqCst fence + Box::from_raw
//!   daw_studio_destroy  --[handle_ptr]--> Box::from_raw + *handle_ptr = NULL
//! ```
//!
//! ### Mitigated CWEs
//!
//! - **CWE-476 (NULL Pointer Dereference)**: Every required pointer is checked
//!   via [`check_non_null`] before dereferencing. `daw_studio_free_bytes(NULL, ...)`
//!   and `daw_studio_destroy` on an already-NULL `*handle_ptr` are safe no-ops.
//! - **CWE-125 / CWE-787 (Out-of-Bounds & Buffer Overlap)**:
//!   - Input JSON slices are bounded to `[2, MAX_PROJECT_BYTES]` (`4 MiB`), checked
//!     against address-space wraparound (`checked_add`), and checked for interior NULs
//!     and valid UTF-8 before constructing `&str`.
//!   - Stereo output buffers are bounded to `[1, MAX_BLOCK_FRAMES]` (`65_536`) frames
//!     and verified disjoint as `usize` byte intervals `[start, start + frames * 8)`
//!     via [`check_no_overlap`] before forming two `&mut [f64]` references (avoiding
//!     both memory corruption and Rust aliasing UB).
//! - **CWE-190 / CWE-400 (Integer Overflow / Resource Exhaustion)**: Checked
//!   multiplication for byte lengths (`frames * 8`), `isize::MAX` guard before
//!   `slice::from_raw_parts*`, and `MAX_FFI_ALLOC_BYTES` (`67_108_864` = `64 MiB`)
//!   bound on FFI-allocated byte buffers.
//! - **CWE-415 / CWE-416 (Double Free / Use-After-Free)**: `daw_studio_destroy`
//!   takes `DawStudioHandle **handle_ptr`, writes `NULL` back to `*handle_ptr`
//!   before dropping `Box<DawStudioHandle>`, and treats `*handle_ptr == NULL` as
//!   `DAW_STATUS_OK`. `daw_studio_free_bytes` volatile-zeroes every byte with a
//!   `SeqCst` compiler fence prior to `Box::from_raw` reclamation.
//! - **ABI Unwind Safety**: Every `extern "C"` function wraps its entire body in
//!   `std::panic::catch_unwind(AssertUnwindSafe(...))`.

#![deny(unsafe_op_in_unsafe_fn)]
#![warn(rust_2018_idioms)]

use std::cell::RefCell;
use std::ffi::c_char;
use std::mem::{align_of, size_of};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::slice;
use std::sync::atomic::{compiler_fence, Ordering};

use daw_studio_engine::{StudioError, StudioSession, MAX_BLOCK_FRAMES, MAX_PROJECT_BYTES};

/// Maximum FFI-allocated byte buffer size accepted for export or reclamation (`64 MiB`).
pub const MAX_FFI_ALLOC_BYTES: usize = 67_108_864;

/// Maximum byte length retained in the thread-local diagnostic error string.
const MAX_ERROR_BYTES: usize = 4_096;

/// Operation succeeded.
pub const DAW_STATUS_OK: i32 = 0;
/// Required pointer argument was NULL (**CWE-476**).
pub const DAW_STATUS_NULL_POINTER: i32 = 1;
/// Argument failed alignment, aliasing, wraparound, range, or NUL checks (**CWE-20**).
pub const DAW_STATUS_INVALID_ARGUMENT: i32 = 2;
/// Frame count, byte length, or budget exceeded hard bounds (**CWE-400**).
pub const DAW_STATUS_LIMIT_EXCEEDED: i32 = 3;
/// Stereo output buffers or handle storage overlap in memory (**CWE-787 / CWE-125**).
pub const DAW_STATUS_OVERLAPPING_BUFFERS: i32 = 4;
/// Input JSON payload was not valid UTF-8 (**CWE-20**).
pub const DAW_STATUS_INVALID_UTF8: i32 = 5;
/// Underlying `daw-studio-engine` rejected the operation.
pub const DAW_STATUS_ENGINE_ERROR: i32 = 6;
/// Unexpected Rust panic caught at the C-ABI boundary.
pub const DAW_STATUS_PANIC: i32 = 7;

/// Warrant-aligned status enum mirroring `FfiStatus` in `daw-studio-ffi.warrant`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum FfiStatus {
    /// Operation succeeded (`0`).
    Ok = DAW_STATUS_OK,
    /// NULL pointer rejected (`1`).
    NullPointer = DAW_STATUS_NULL_POINTER,
    /// Invalid argument, alignment, aliasing, wraparound, or interior NUL (`2`).
    InvalidArgument = DAW_STATUS_INVALID_ARGUMENT,
    /// Hard frame or byte limit exceeded (`3`).
    LimitExceeded = DAW_STATUS_LIMIT_EXCEEDED,
    /// Overlapping memory regions rejected (`4`).
    OverlappingBuffers = DAW_STATUS_OVERLAPPING_BUFFERS,
    /// Invalid UTF-8 byte sequence (`5`).
    InvalidUtf8 = DAW_STATUS_INVALID_UTF8,
    /// Engine error (`6`).
    EngineError = DAW_STATUS_ENGINE_ERROR,
    /// Caught Rust panic (`7`).
    PanicCaught = DAW_STATUS_PANIC,
}

impl FfiStatus {
    /// Convert this status enum into the C-ABI `int32_t` return code.
    #[must_use]
    pub const fn code(self) -> i32 {
        self as i32
    }
}

/// Opaque multi-track DAW studio session handle exposed across the C ABI.
#[repr(C)]
pub struct DawStudioHandle {
    session: StudioSession,
}

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

fn clear_last_error() {
    LAST_ERROR.with(|cell| {
        cell.borrow_mut().clear();
    });
}

fn set_last_error(msg: &str) {
    let mut sanitized = String::with_capacity(msg.len().min(MAX_ERROR_BYTES));
    for ch in msg.chars() {
        let mapped = if ch == '\0' { ' ' } else { ch };
        if sanitized.len() + mapped.len_utf8() > MAX_ERROR_BYTES {
            break;
        }
        sanitized.push(mapped);
    }
    LAST_ERROR.with(|cell| {
        *cell.borrow_mut() = sanitized;
    });
}

#[inline]
fn fail_with(status: i32, msg: &str) -> i32 {
    set_last_error(msg);
    status
}

#[inline]
fn map_studio_error(err: &StudioError) -> i32 {
    match err {
        StudioError::LimitExceeded(_) => DAW_STATUS_LIMIT_EXCEEDED,
        StudioError::InvalidParameter(_) | StudioError::NonFinite(_) => DAW_STATUS_INVALID_ARGUMENT,
        StudioError::JsonSyntax(_)
        | StudioError::JsonDepth(_)
        | StudioError::JsonPrototypeKey(_)
        | StudioError::ArithmeticOverflow(_)
        | StudioError::InstrumentFailure(_)
        | StudioError::MixerFailure(_)
        | StudioError::PcmFailure(_) => DAW_STATUS_ENGINE_ERROR,
    }
}

// ============================================================================
// Warrant-Aligned Pure Validation Helpers (code/specs/daw-studio-ffi.warrant)
// ============================================================================

/// Reject `addr == 0` with [`FfiStatus::NullPointer`].
///
/// Mirrors `check_non_null(addr: U64)` in `daw-studio-ffi.warrant`.
pub fn check_non_null(addr: u64) -> Result<u64, FfiStatus> {
    if addr == 0 {
        return Err(FfiStatus::NullPointer);
    }
    Ok(addr)
}

/// Validate stereo block frame count against `[1, MAX_BLOCK_FRAMES]` (`1..=65536`).
///
/// Mirrors `check_stereo_frames(frames: U64)` in `daw-studio-ffi.warrant`.
pub fn check_stereo_frames(frames: u64) -> Result<u64, FfiStatus> {
    if frames == 0 || frames > MAX_BLOCK_FRAMES as u64 {
        return Err(FfiStatus::LimitExceeded);
    }
    Ok(frames)
}

/// Validate JSON project byte length against `[2, MAX_PROJECT_BYTES]` (`2..=4194304`).
///
/// Mirrors `check_project_bytes(byte_len: U64)` in `daw-studio-ffi.warrant`.
pub fn check_project_bytes(byte_len: u64) -> Result<u64, FfiStatus> {
    if byte_len < 2 || byte_len > MAX_PROJECT_BYTES as u64 {
        return Err(FfiStatus::LimitExceeded);
    }
    Ok(byte_len)
}

/// Verify two byte intervals `[a_start, a_start + a_len)` and `[b_start, b_start + b_len)`
/// are disjoint using overflow-free `u128` endpoint arithmetic.
///
/// ```text
///   Disjoint iff:  a_end <= b_start   OR   b_end <= a_start
///
///   [--- A ---) [--- B ---)     -> a_end <= b_start  => Ok(true)
///   [--- A ---)
///        [--- B ---)            -> overlaps          => Err(OverlappingBuffers)
/// ```
///
/// Mirrors `check_no_overlap(a_start, a_len, b_start, b_len)` in `daw-studio-ffi.warrant`.
pub fn check_no_overlap(
    a_start: u64,
    a_len: u64,
    b_start: u64,
    b_len: u64,
) -> Result<bool, FfiStatus> {
    let a_end = u128::from(a_start) + u128::from(a_len);
    let b_end = u128::from(b_start) + u128::from(b_len);
    if a_end <= u128::from(b_start) || b_end <= u128::from(a_start) {
        Ok(true)
    } else {
        Err(FfiStatus::OverlappingBuffers)
    }
}

// ============================================================================
// Pure Pointer / Address / UTF-8 Pre-Flight Validators (Zero `unsafe`)
// ============================================================================

#[inline]
fn check_addr_range(addr: usize, byte_len: usize, align: usize, label: &str) -> Result<(), (i32, String)> {
    if check_non_null(addr as u64).is_err() {
        return Err((DAW_STATUS_NULL_POINTER, format!("{label} pointer is NULL")));
    }
    if !addr.is_multiple_of(align) {
        return Err((
            DAW_STATUS_INVALID_ARGUMENT,
            format!("{label} pointer is misaligned (required alignment {align})"),
        ));
    }
    if byte_len > (isize::MAX as usize) {
        return Err((
            DAW_STATUS_LIMIT_EXCEEDED,
            format!("{label} byte length {byte_len} exceeds isize::MAX"),
        ));
    }
    if addr.checked_add(byte_len).is_none() {
        return Err((
            DAW_STATUS_INVALID_ARGUMENT,
            format!("{label} pointer + length wraps address space"),
        ));
    }
    Ok(())
}

fn validate_out_pair_addrs(out_ptr_addr: usize, out_len_addr: usize) -> Result<(), (i32, String)> {
    check_addr_range(
        out_ptr_addr,
        size_of::<*mut u8>(),
        align_of::<*mut u8>(),
        "out_ptr",
    )?;
    check_addr_range(
        out_len_addr,
        size_of::<usize>(),
        align_of::<usize>(),
        "out_len",
    )?;
    if check_no_overlap(
        out_ptr_addr as u64,
        size_of::<*mut u8>() as u64,
        out_len_addr as u64,
        size_of::<usize>() as u64,
    )
    .is_err()
    {
        return Err((
            DAW_STATUS_INVALID_ARGUMENT,
            "out_ptr and out_len must not alias or overlap".to_string(),
        ));
    }
    Ok(())
}

fn validate_handle_disjoint_from_out(
    handle_addr: usize,
    out_ptr_addr: usize,
    out_len_addr: usize,
) -> Result<(), (i32, String)> {
    let handle_len = size_of::<DawStudioHandle>() as u64;
    if check_no_overlap(
        handle_addr as u64,
        handle_len,
        out_ptr_addr as u64,
        size_of::<*mut u8>() as u64,
    )
    .is_err()
        || check_no_overlap(
            handle_addr as u64,
            handle_len,
            out_len_addr as u64,
            size_of::<usize>() as u64,
        )
        .is_err()
    {
        return Err((
            DAW_STATUS_INVALID_ARGUMENT,
            "handle storage must not overlap output pointers".to_string(),
        ));
    }
    Ok(())
}

fn validate_json_utf8(bytes: &[u8]) -> Result<&str, (i32, String)> {
    if bytes.contains(&0) {
        return Err((
            DAW_STATUS_INVALID_ARGUMENT,
            "JSON payload contains forbidden interior NUL byte".to_string(),
        ));
    }
    std::str::from_utf8(bytes).map_err(|e| {
        (
            DAW_STATUS_INVALID_UTF8,
            format!("JSON payload is not valid UTF-8: {e}"),
        )
    })
}

fn utf8_prefix_len(s: &str, max_bytes: usize) -> usize {
    let mut n = s.len().min(max_bytes);
    while n > 0 && !s.is_char_boundary(n) {
        n -= 1;
    }
    n
}

fn prepare_boxed_bytes(bytes: Vec<u8>) -> Result<Option<Box<[u8]>>, (i32, String)> {
    let len = bytes.len();
    if len > MAX_FFI_ALLOC_BYTES || len > (isize::MAX as usize) {
        return Err((
            DAW_STATUS_LIMIT_EXCEEDED,
            format!("output byte length {len} exceeds MAX_FFI_ALLOC_BYTES ({MAX_FFI_ALLOC_BYTES})"),
        ));
    }
    if len == 0 {
        Ok(None)
    } else {
        Ok(Some(bytes.into_boxed_slice()))
    }
}

// ============================================================================
// Confined C-ABI Entry Points (ALL `unsafe` lives strictly in these 8 fns)
// ============================================================================

/// Create a new empty [`DawStudioHandle`] session.
///
/// # Safety
/// - `out_handle` must be a valid, aligned, non-null pointer to writable `*mut DawStudioHandle` storage.
#[no_mangle]
pub unsafe extern "C" fn daw_studio_create(
    sample_rate_hz: f64,
    tempo_bpm: f64,
    ppqn: u16,
    out_handle: *mut *mut DawStudioHandle,
) -> i32 {
    let res = catch_unwind(AssertUnwindSafe(|| -> i32 {
        if let Err((code, msg)) = check_addr_range(
            out_handle as usize,
            size_of::<*mut DawStudioHandle>(),
            align_of::<*mut DawStudioHandle>(),
            "out_handle",
        ) {
            return fail_with(code, &msg);
        }

        // SAFETY: `out_handle` is verified non-null, aligned, and non-wrapping.
        unsafe {
            *out_handle = ptr::null_mut();
        }

        let session = match StudioSession::new(sample_rate_hz, tempo_bpm, ppqn) {
            Ok(s) => s,
            Err(e) => return fail_with(map_studio_error(&e), &e.to_string()),
        };

        let raw = Box::into_raw(Box::new(DawStudioHandle { session }));
        // SAFETY: `out_handle` was verified valid writable storage above.
        unsafe {
            *out_handle = raw;
        }
        clear_last_error();
        DAW_STATUS_OK
    }));

    res.unwrap_or_else(|_| fail_with(DAW_STATUS_PANIC, "panic caught in daw_studio_create"))
}

/// Destroy a [`DawStudioHandle`] and write `NULL` back to `*handle_ptr`.
///
/// If `handle_ptr` is valid and `*handle_ptr` is already `NULL`, returns
/// [`DAW_STATUS_OK`] as an idempotent double-destroy no-op (**CWE-415 / CWE-416**).
///
/// # Safety
/// - `handle_ptr` must be a valid, aligned, non-null pointer to `*mut DawStudioHandle`.
/// - When `*handle_ptr` is non-null, it must be a handle produced by [`daw_studio_create`]
///   that has not already been destroyed via an aliased pointer.
#[no_mangle]
pub unsafe extern "C" fn daw_studio_destroy(handle_ptr: *mut *mut DawStudioHandle) -> i32 {
    let res = catch_unwind(AssertUnwindSafe(|| -> i32 {
        if let Err((code, msg)) = check_addr_range(
            handle_ptr as usize,
            size_of::<*mut DawStudioHandle>(),
            align_of::<*mut DawStudioHandle>(),
            "handle_ptr",
        ) {
            return fail_with(code, &msg);
        }

        // SAFETY: `handle_ptr` is verified non-null, aligned, and non-wrapping.
        let raw = unsafe { *handle_ptr };
        if raw.is_null() {
            clear_last_error();
            return DAW_STATUS_OK;
        }

        if let Err((code, msg)) = check_addr_range(
            raw as usize,
            size_of::<DawStudioHandle>(),
            align_of::<DawStudioHandle>(),
            "handle",
        ) {
            return fail_with(code, &msg);
        }

        if check_no_overlap(
            handle_ptr as usize as u64,
            size_of::<*mut DawStudioHandle>() as u64,
            raw as usize as u64,
            size_of::<DawStudioHandle>() as u64,
        )
        .is_err()
        {
            return fail_with(
                DAW_STATUS_OVERLAPPING_BUFFERS,
                "handle_ptr storage overlaps target DawStudioHandle",
            );
        }

        // Clear caller slot before dropping to prevent re-entrant / double-free use.
        // SAFETY: `handle_ptr` is valid writable storage and `raw` was produced by `Box::into_raw`.
        unsafe {
            *handle_ptr = ptr::null_mut();
            drop(Box::from_raw(raw));
        }

        clear_last_error();
        DAW_STATUS_OK
    }));

    res.unwrap_or_else(|_| fail_with(DAW_STATUS_PANIC, "panic caught in daw_studio_destroy"))
}

/// Transactionally parse and load a UTF-8 `StudioProject` JSON document into `handle`.
///
/// # Safety
/// - `handle` must be a valid, aligned, non-null handle from [`daw_studio_create`].
/// - `json_ptr` must point to at least `json_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn daw_studio_load_json(
    handle: *mut DawStudioHandle,
    json_ptr: *const u8,
    json_len: usize,
) -> i32 {
    let res = catch_unwind(AssertUnwindSafe(|| -> i32 {
        if let Err((code, msg)) = check_addr_range(
            handle as usize,
            size_of::<DawStudioHandle>(),
            align_of::<DawStudioHandle>(),
            "handle",
        ) {
            return fail_with(code, &msg);
        }

        if check_non_null(json_ptr as usize as u64).is_err() {
            return fail_with(DAW_STATUS_NULL_POINTER, "json_ptr is NULL");
        }
        if check_project_bytes(json_len as u64).is_err() {
            return fail_with(
                DAW_STATUS_LIMIT_EXCEEDED,
                &format!("json_len {json_len} outside [2, {MAX_PROJECT_BYTES}]"),
            );
        }
        if let Err((code, msg)) =
            check_addr_range(json_ptr as usize, json_len, align_of::<u8>(), "json_ptr")
        {
            return fail_with(code, &msg);
        }
        if check_no_overlap(
            handle as usize as u64,
            size_of::<DawStudioHandle>() as u64,
            json_ptr as usize as u64,
            json_len as u64,
        )
        .is_err()
        {
            return fail_with(
                DAW_STATUS_OVERLAPPING_BUFFERS,
                "json_ptr overlaps handle storage",
            );
        }

        // SAFETY: `json_ptr` is non-null, non-wrapping, disjoint from `handle`, and `json_len <= MAX_PROJECT_BYTES`.
        let bytes = unsafe { slice::from_raw_parts(json_ptr, json_len) };
        let json_str = match validate_json_utf8(bytes) {
            Ok(s) => s,
            Err((code, msg)) => return fail_with(code, &msg),
        };

        // SAFETY: `handle` is verified non-null, aligned, and disjoint from `json_ptr`.
        let handle_ref = unsafe { &mut *handle };
        match handle_ref.session.load_project_json(json_str) {
            Ok(()) => {
                clear_last_error();
                DAW_STATUS_OK
            }
            Err(e) => fail_with(map_studio_error(&e), &e.to_string()),
        }
    }));

    res.unwrap_or_else(|_| fail_with(DAW_STATUS_PANIC, "panic caught in daw_studio_load_json"))
}

/// Serialize the active project in `handle` to canonical compact UTF-8 JSON bytes.
///
/// Caller owns the returned buffer and must release it with [`daw_studio_free_bytes`].
///
/// # Safety
/// - `handle` must be a valid, aligned, non-null handle from [`daw_studio_create`].
/// - `out_ptr` and `out_len` must be valid, aligned, non-null, and non-aliasing.
#[no_mangle]
pub unsafe extern "C" fn daw_studio_save_json(
    handle: *const DawStudioHandle,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    let res = catch_unwind(AssertUnwindSafe(|| -> i32 {
        if let Err((code, msg)) = validate_out_pair_addrs(out_ptr as usize, out_len as usize) {
            return fail_with(code, &msg);
        }
        // SAFETY: `out_ptr` and `out_len` are verified non-null, aligned, non-wrapping, and disjoint.
        unsafe {
            *out_ptr = ptr::null_mut();
            *out_len = 0;
        }

        if let Err((code, msg)) = check_addr_range(
            handle as usize,
            size_of::<DawStudioHandle>(),
            align_of::<DawStudioHandle>(),
            "handle",
        ) {
            return fail_with(code, &msg);
        }
        if let Err((code, msg)) =
            validate_handle_disjoint_from_out(handle as usize, out_ptr as usize, out_len as usize)
        {
            return fail_with(code, &msg);
        }

        // SAFETY: `handle` is verified non-null, aligned, and disjoint from out-pointers.
        let handle_ref = unsafe { &*handle };
        let json = match handle_ref.session.to_project_json() {
            Ok(s) => s,
            Err(e) => return fail_with(map_studio_error(&e), &e.to_string()),
        };

        match prepare_boxed_bytes(json.into_bytes()) {
            Ok(Some(boxed)) => {
                let len = boxed.len();
                let raw = Box::into_raw(boxed) as *mut u8;
                // SAFETY: `out_ptr` and `out_len` were verified valid writable storage above.
                unsafe {
                    *out_ptr = raw;
                    *out_len = len;
                }
                clear_last_error();
                DAW_STATUS_OK
            }
            Ok(None) => {
                clear_last_error();
                DAW_STATUS_OK
            }
            Err((code, msg)) => fail_with(code, &msg),
        }
    }));

    res.unwrap_or_else(|_| fail_with(DAW_STATUS_PANIC, "panic caught in daw_studio_save_json"))
}

/// Render `frames` stereo `f64` samples into disjoint caller-owned buffers.
///
/// # Safety
/// - `handle` must be a valid, aligned, non-null handle from [`daw_studio_create`].
/// - `left_ptr` and `right_ptr` must be valid, aligned, non-null, disjoint writable
///   arrays of at least `frames` `f64` elements.
#[no_mangle]
pub unsafe extern "C" fn daw_studio_render_stereo(
    handle: *mut DawStudioHandle,
    left_ptr: *mut f64,
    right_ptr: *mut f64,
    frames: usize,
) -> i32 {
    let res = catch_unwind(AssertUnwindSafe(|| -> i32 {
        if let Err((code, msg)) = check_addr_range(
            handle as usize,
            size_of::<DawStudioHandle>(),
            align_of::<DawStudioHandle>(),
            "handle",
        ) {
            return fail_with(code, &msg);
        }

        if check_non_null(left_ptr as usize as u64).is_err() {
            return fail_with(DAW_STATUS_NULL_POINTER, "left_ptr is NULL");
        }
        if check_non_null(right_ptr as usize as u64).is_err() {
            return fail_with(DAW_STATUS_NULL_POINTER, "right_ptr is NULL");
        }

        if check_stereo_frames(frames as u64).is_err() {
            return fail_with(
                DAW_STATUS_LIMIT_EXCEEDED,
                &format!("frames {frames} outside [1, {MAX_BLOCK_FRAMES}]"),
            );
        }

        let Some(byte_len) = frames.checked_mul(size_of::<f64>()) else {
            return fail_with(DAW_STATUS_LIMIT_EXCEEDED, "stereo byte length overflow");
        };

        if let Err((code, msg)) =
            check_addr_range(left_ptr as usize, byte_len, align_of::<f64>(), "left_ptr")
        {
            return fail_with(code, &msg);
        }
        if let Err((code, msg)) =
            check_addr_range(right_ptr as usize, byte_len, align_of::<f64>(), "right_ptr")
        {
            return fail_with(code, &msg);
        }

        if check_no_overlap(
            left_ptr as usize as u64,
            byte_len as u64,
            right_ptr as usize as u64,
            byte_len as u64,
        )
        .is_err()
        {
            return fail_with(
                DAW_STATUS_OVERLAPPING_BUFFERS,
                "left_ptr and right_ptr output buffers overlap",
            );
        }

        if check_no_overlap(
            handle as usize as u64,
            size_of::<DawStudioHandle>() as u64,
            left_ptr as usize as u64,
            byte_len as u64,
        )
        .is_err()
            || check_no_overlap(
                handle as usize as u64,
                size_of::<DawStudioHandle>() as u64,
                right_ptr as usize as u64,
                byte_len as u64,
            )
            .is_err()
        {
            return fail_with(
                DAW_STATUS_OVERLAPPING_BUFFERS,
                "stereo output buffer overlaps handle storage",
            );
        }

        // SAFETY: `handle`, `left_ptr`, and `right_ptr` are non-null, aligned, non-wrapping,
        // pairwise disjoint in memory, and bounded by `MAX_BLOCK_FRAMES`.
        let (handle_ref, left, right) = unsafe {
            (
                &mut *handle,
                slice::from_raw_parts_mut(left_ptr, frames),
                slice::from_raw_parts_mut(right_ptr, frames),
            )
        };

        match handle_ref.session.render_block(left, right) {
            Ok(()) => {
                clear_last_error();
                DAW_STATUS_OK
            }
            Err(e) => fail_with(map_studio_error(&e), &e.to_string()),
        }
    }));

    res.unwrap_or_else(|_| fail_with(DAW_STATUS_PANIC, "panic caught in daw_studio_render_stereo"))
}

/// Deterministically reset playback and bounce `duration_seconds` of stereo 16-bit RIFF/WAVE.
///
/// Caller owns the returned buffer and must release it with [`daw_studio_free_bytes`].
///
/// # Safety
/// - `handle` must be a valid, aligned, non-null handle from [`daw_studio_create`].
/// - `out_ptr` and `out_len` must be valid, aligned, non-null, and non-aliasing.
#[no_mangle]
pub unsafe extern "C" fn daw_studio_bounce_wav(
    handle: *mut DawStudioHandle,
    duration_seconds: f64,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    let res = catch_unwind(AssertUnwindSafe(|| -> i32 {
        if let Err((code, msg)) = validate_out_pair_addrs(out_ptr as usize, out_len as usize) {
            return fail_with(code, &msg);
        }
        // SAFETY: `out_ptr` and `out_len` are verified non-null, aligned, non-wrapping, and disjoint.
        unsafe {
            *out_ptr = ptr::null_mut();
            *out_len = 0;
        }

        if let Err((code, msg)) = check_addr_range(
            handle as usize,
            size_of::<DawStudioHandle>(),
            align_of::<DawStudioHandle>(),
            "handle",
        ) {
            return fail_with(code, &msg);
        }
        if let Err((code, msg)) =
            validate_handle_disjoint_from_out(handle as usize, out_ptr as usize, out_len as usize)
        {
            return fail_with(code, &msg);
        }

        // SAFETY: `handle` is verified non-null, aligned, and disjoint from out-pointers.
        let handle_ref = unsafe { &mut *handle };
        let wav = match handle_ref.session.bounce_wav_bytes(duration_seconds) {
            Ok(bytes) => bytes,
            Err(e) => return fail_with(map_studio_error(&e), &e.to_string()),
        };

        match prepare_boxed_bytes(wav) {
            Ok(Some(boxed)) => {
                let len = boxed.len();
                let raw = Box::into_raw(boxed) as *mut u8;
                // SAFETY: `out_ptr` and `out_len` were verified valid writable storage above.
                unsafe {
                    *out_ptr = raw;
                    *out_len = len;
                }
                clear_last_error();
                DAW_STATUS_OK
            }
            Ok(None) => {
                clear_last_error();
                DAW_STATUS_OK
            }
            Err((code, msg)) => fail_with(code, &msg),
        }
    }));

    res.unwrap_or_else(|_| fail_with(DAW_STATUS_PANIC, "panic caught in daw_studio_bounce_wav"))
}

/// Copy the calling thread's last error message (UTF-8 + NUL terminator) into `buf_ptr`.
///
/// Returns the full byte length of the error (excluding NUL), or `0` if empty,
/// `buf_ptr` is NULL / wrapping, or `buf_cap == 0`. Truncation snaps down to a
/// valid UTF-8 character boundary and always writes a trailing NUL byte.
///
/// # Safety
/// - If `buf_ptr` is non-null and `buf_cap > 0`, `buf_ptr` must point to at least
///   `buf_cap` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn daw_studio_last_error(buf_ptr: *mut c_char, buf_cap: usize) -> usize {
    let res = catch_unwind(AssertUnwindSafe(|| -> usize {
        if buf_ptr.is_null() || buf_cap == 0 {
            return 0;
        }
        if buf_cap > (isize::MAX as usize) || (buf_ptr as usize).checked_add(buf_cap).is_none() {
            return 0;
        }

        LAST_ERROR.with(|cell| {
            let msg = cell.borrow();
            let dst = buf_ptr as *mut u8;
            if msg.is_empty() {
                // SAFETY: `buf_ptr` is non-null, non-wrapping, and `buf_cap >= 1`.
                unsafe {
                    *dst = 0;
                }
                return 0;
            }

            let full_len = msg.len();
            let copy_len = utf8_prefix_len(&msg, buf_cap - 1);
            if check_no_overlap(
                msg.as_ptr() as usize as u64,
                full_len as u64,
                dst as usize as u64,
                buf_cap as u64,
            )
            .is_err()
            {
                return 0;
            }
            // SAFETY: `dst` has at least `buf_cap >= copy_len + 1` writable bytes and is
            // verified disjoint from `msg`'s backing buffer via `check_no_overlap`.
            unsafe {
                if copy_len > 0 {
                    ptr::copy_nonoverlapping(msg.as_ptr(), dst, copy_len);
                }
                *dst.add(copy_len) = 0;
            }
            full_len
        })
    }));

    res.unwrap_or(0)
}

/// Volatile-zero and free a byte buffer allocated by [`daw_studio_save_json`] or
/// [`daw_studio_bounce_wav`].
///
/// Passing `NULL` or `len == 0` is a safe no-op (**CWE-476**).
///
/// # Safety
/// - When non-null and `len > 0`, `ptr` and `len` must match an allocation previously
///   returned by [`daw_studio_save_json`] or [`daw_studio_bounce_wav`] that has not
///   already been freed (**CWE-415 / CWE-416**).
#[no_mangle]
pub unsafe extern "C" fn daw_studio_free_bytes(ptr: *mut u8, len: usize) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if ptr.is_null() || len == 0 {
            return;
        }
        if check_addr_range(ptr as usize, len, align_of::<u8>(), "ptr").is_err() {
            return;
        }
        if len > MAX_FFI_ALLOC_BYTES {
            return;
        }

        let slice_ptr = ptr::slice_from_raw_parts_mut(ptr, len);
        // SAFETY: `ptr` was allocated via `Box::into_raw` with exact byte length `len`
        // and verified non-null, aligned, non-wrapping, and within `MAX_FFI_ALLOC_BYTES`.
        let mut boxed = unsafe { Box::from_raw(slice_ptr) };
        for slot in boxed.iter_mut() {
            // SAFETY: `slot` points to an initialized element of the owned `Box<[u8]>`.
            unsafe { ptr::write_volatile(slot, 0) };
        }
        compiler_fence(Ordering::SeqCst);
        drop(boxed);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warrant_helpers_match_spec_examples() {
        assert_eq!(check_non_null(0), Err(FfiStatus::NullPointer));
        assert_eq!(check_non_null(4096), Ok(4096));

        assert_eq!(check_stereo_frames(0), Err(FfiStatus::LimitExceeded));
        assert_eq!(check_stereo_frames(512), Ok(512));
        assert_eq!(check_stereo_frames(65_536), Ok(65_536));
        assert_eq!(check_stereo_frames(65_537), Err(FfiStatus::LimitExceeded));

        assert_eq!(check_project_bytes(0), Err(FfiStatus::LimitExceeded));
        assert_eq!(check_project_bytes(1), Err(FfiStatus::LimitExceeded));
        assert_eq!(check_project_bytes(2), Ok(2));
        assert_eq!(check_project_bytes(4_194_304), Ok(4_194_304));
        assert_eq!(
            check_project_bytes(4_194_305),
            Err(FfiStatus::LimitExceeded)
        );

        assert_eq!(
            check_no_overlap(1000, 128, 1064, 128),
            Err(FfiStatus::OverlappingBuffers)
        );
        assert_eq!(
            check_no_overlap(1064, 128, 1000, 128),
            Err(FfiStatus::OverlappingBuffers)
        );
        assert_eq!(check_no_overlap(1000, 128, 1128, 128), Ok(true));
        assert_eq!(check_no_overlap(1128, 128, 1000, 128), Ok(true));
        assert_eq!(
            check_no_overlap(u64::MAX - 10, 20, u64::MAX - 5, 10),
            Err(FfiStatus::OverlappingBuffers)
        );
    }

    #[test]
    fn utf8_prefix_truncation_preserves_multibyte_boundaries() {
        let s = "err: αβγ"; // "err: " = 5 bytes, α = 2, β = 2, γ = 2
        assert_eq!(utf8_prefix_len(s, 0), 0);
        assert_eq!(utf8_prefix_len(s, 5), 5);
        assert_eq!(utf8_prefix_len(s, 6), 5); // splits 'α' -> backs up to 5
        assert_eq!(utf8_prefix_len(s, 7), 7);
        assert_eq!(utf8_prefix_len(s, 8), 7); // splits 'β' -> backs up to 7
        assert_eq!(utf8_prefix_len(s, 100), s.len());
    }

    #[test]
    fn error_sanitization_strips_interior_nuls_and_bounds_length() {
        set_last_error("bad\0input");
        LAST_ERROR.with(|cell| {
            assert_eq!(&*cell.borrow(), "bad input");
        });

        let huge = "x".repeat(MAX_ERROR_BYTES + 250);
        set_last_error(&huge);
        LAST_ERROR.with(|cell| {
            assert_eq!(cell.borrow().len(), MAX_ERROR_BYTES);
        });

        clear_last_error();
        LAST_ERROR.with(|cell| {
            assert!(cell.borrow().is_empty());
        });
    }

    #[test]
    fn addr_range_and_out_pair_validators_reject_invalid_inputs() {
        assert!(matches!(
            check_addr_range(0, 8, 8, "x"),
            Err((DAW_STATUS_NULL_POINTER, _))
        ));
        assert!(matches!(
            check_addr_range(0x1001, 8, 8, "x"),
            Err((DAW_STATUS_INVALID_ARGUMENT, _))
        ));
        assert!(matches!(
            check_addr_range(usize::MAX - 4, 8, 1, "x"),
            Err((DAW_STATUS_INVALID_ARGUMENT, _))
        ));
        assert!(matches!(
            validate_out_pair_addrs(0x1000, 0x1000),
            Err((DAW_STATUS_INVALID_ARGUMENT, _))
        ));
        assert!(matches!(
            validate_out_pair_addrs(0x1000, 0x1000 + size_of::<*mut u8>()),
            Ok(())
        ));
    }
}
