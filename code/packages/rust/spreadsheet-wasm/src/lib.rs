//! # spreadsheet-wasm
//!
//! The thin `extern "C"` + linear-memory ABI that lets a JavaScript host drive
//! [`spreadsheet_core_wasm::SpreadsheetSession`] after this crate is compiled to
//! `wasm32-unknown-unknown`. It is the *boundary*, not the logic: it owns
//! string marshalling across linear memory and nothing else. All spreadsheet
//! behaviour lives below it (`spreadsheet-core-wasm` → `spreadsheet-core`).
//!
//! This is the repo's zero-dependency WASM convention — no `wasm-bindgen`, no
//! third-party FFI framework — just hand-written `#[no_mangle] extern "C"`
//! exports and a tiny memory protocol the JS loader mirrors.
//!
//! ## Memory protocol
//!
//! WASM linear memory is a flat byte array shared with JS. Strings cross it as
//! `(ptr, len)` pairs:
//!
//! - **JS → WASM (inputs):** JS calls [`alloc`]`(len)`, writes `len` UTF-8
//!   bytes at the returned pointer, passes `(ptr, len)`, and frees the buffer
//!   with [`dealloc`]`(ptr, len)` after the call returns.
//! - **WASM → JS (outputs):** each string-returning export allocates a buffer
//!   laid out as `[len: u32 little-endian][len bytes of UTF-8]` and returns its
//!   pointer. JS reads the 4-byte length, then the bytes, then frees the whole
//!   buffer with [`dealloc`]`(ptr, 4 + len)`.
//!
//! Every allocation uses an explicit [`Layout`] with `align = 1`, and `dealloc`
//! rebuilds the *same* layout from the `len` JS passes back — so there is never
//! a capacity mismatch between allocation and free (the classic source of
//! unsoundness in hand-rolled WASM ABIs).
//!
//! ## Session model
//!
//! A single global [`SpreadsheetSession`] lives in thread-local storage (WASM
//! is single-threaded). [`reset`] starts a fresh sheet; the JS loader calls it
//! from its `createSpreadsheet()` so each new workbook begins clean. One live
//! workbook at a time is all the VisiCalc demos need.

use std::alloc::{alloc as raw_alloc, dealloc as raw_dealloc, Layout};
use std::cell::RefCell;

use spreadsheet_core_wasm::SpreadsheetSession;

thread_local! {
    static SESSION: RefCell<SpreadsheetSession> = RefCell::new(SpreadsheetSession::new());
}

// ---------------------------------------------------------------------------
// Linear-memory allocator exports.
// ---------------------------------------------------------------------------

/// Allocate `len` bytes of linear memory and return a pointer to them. Returns
/// null for a zero-length request. Pair with exactly one [`dealloc`]`(ptr,
/// len)`.
#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    // align = 1: these buffers hold UTF-8 bytes with no alignment needs. A
    // request so large the layout is invalid (> isize::MAX) returns null
    // rather than panicking — a panic would trap the whole WASM module.
    let layout = match Layout::from_size_align(len, 1) {
        Ok(l) => l,
        Err(_) => return std::ptr::null_mut(),
    };
    // SAFETY: `layout` has non-zero size; a null return is handled by the
    // caller (JS checks for 0). No other invariants.
    unsafe { raw_alloc(layout) }
}

/// Free a buffer previously returned by [`alloc`] or by a string-returning
/// export (in which case `len` is `4 + payload_length`).
///
/// # Safety
/// `ptr` and `len` must exactly match a prior allocation made by this module
/// and not yet freed. This holds when the JS loader follows the documented
/// protocol; it is the loader's responsibility, mirrored here.
#[no_mangle]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    let layout = match Layout::from_size_align(len, 1) {
        Ok(l) => l,
        Err(_) => return,
    };
    raw_dealloc(ptr, layout);
}

// ---------------------------------------------------------------------------
// Marshalling helpers (private).
// ---------------------------------------------------------------------------

/// Read a `(ptr, len)` input as an owned `String`. Invalid UTF-8 is replaced
/// (lossy) rather than panicking — the host should never send invalid UTF-8,
/// but the ABI stays total if it does.
///
/// # Safety
/// `ptr` must point to `len` readable bytes (or be null with `len == 0`).
unsafe fn read_input(ptr: *const u8, len: usize) -> String {
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    let slice = std::slice::from_raw_parts(ptr, len);
    String::from_utf8_lossy(slice).into_owned()
}

/// Read a `(ptr, len)` input as **raw bytes** (a copy). Unlike [`read_input`],
/// this does *not* run the bytes through lossy UTF-8 — a file like `.xlsx` or
/// `.xls` is binary, and lossy decoding would replace every non-UTF-8 byte with
/// U+FFFD and destroy the file. Use this for file bytes; use `read_input` for
/// the text-string ABI (addresses, formulas).
///
/// # Safety
/// `ptr` must point to `len` readable bytes (or be null with `len == 0`).
unsafe fn read_input_bytes(ptr: *const u8, len: usize) -> Vec<u8> {
    if ptr.is_null() || len == 0 {
        return Vec::new();
    }
    std::slice::from_raw_parts(ptr, len).to_vec()
}

/// Pack raw bytes into a freshly allocated `[len: u32 LE][bytes]` buffer and
/// return its pointer. The caller (JS) frees it with `dealloc(ptr, 4 + len)`.
/// This is the byte-level primitive behind [`pack`]; it is also what the file
/// exports return, since a saved `.xlsx`/`.xls` is binary, not a `String`.
fn pack_bytes(bytes: Vec<u8>) -> *mut u8 {
    let payload_len = bytes.len();
    // Guard the length prefix add and the layout the same way `alloc` does:
    // return null on overflow / invalid layout rather than panicking (a panic
    // traps the module) — and never let a wrapped `total` produce a buffer
    // smaller than the bytes we then copy into it.
    let total = match payload_len.checked_add(4) {
        Some(t) => t,
        None => return std::ptr::null_mut(),
    };
    let layout = match Layout::from_size_align(total, 1) {
        Ok(l) => l,
        Err(_) => return std::ptr::null_mut(),
    };
    // SAFETY: `total` ≥ 4 > 0, so the layout has non-zero size. We write
    // exactly `total` bytes (4-byte length prefix + payload) into the freshly
    // allocated region before returning it; nothing else aliases it.
    unsafe {
        let ptr = raw_alloc(layout);
        if ptr.is_null() {
            return ptr;
        }
        let len_prefix = (payload_len as u32).to_le_bytes();
        std::ptr::copy_nonoverlapping(len_prefix.as_ptr(), ptr, 4);
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.add(4), payload_len);
        ptr
    }
}

/// Pack a result string into a `[len: u32 LE][bytes]` buffer — a thin UTF-8
/// wrapper over [`pack_bytes`]. The caller frees it with `dealloc(ptr, 4 + len)`.
fn pack(s: String) -> *mut u8 {
    pack_bytes(s.into_bytes())
}

// ---------------------------------------------------------------------------
// Session exports — each mirrors a `SpreadsheetSession` method.
// ---------------------------------------------------------------------------

/// Replace the global session with a fresh, empty one.
#[no_mangle]
pub extern "C" fn reset() {
    SESSION.with(|s| *s.borrow_mut() = SpreadsheetSession::new());
}

/// `set_cell(a1, raw)` → JSON status string. See
/// [`SpreadsheetSession::set_cell`].
///
/// # Safety
/// The `(ptr, len)` pairs must describe readable byte ranges (see
/// [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn set_cell(
    a1_ptr: *const u8,
    a1_len: usize,
    raw_ptr: *const u8,
    raw_len: usize,
) -> *mut u8 {
    let a1 = read_input(a1_ptr, a1_len);
    let raw = read_input(raw_ptr, raw_len);
    let out = SESSION.with(|s| s.borrow_mut().set_cell(&a1, &raw));
    pack(out)
}

/// `get_value(a1)` → JSON value object. See [`SpreadsheetSession::get_value`].
///
/// # Safety
/// `(ptr, len)` must describe a readable byte range.
#[no_mangle]
pub unsafe extern "C" fn get_value(a1_ptr: *const u8, a1_len: usize) -> *mut u8 {
    let a1 = read_input(a1_ptr, a1_len);
    pack(SESSION.with(|s| s.borrow().get_value(&a1)))
}

/// `get_raw(a1)` → the typed source string. See
/// [`SpreadsheetSession::get_raw`].
///
/// # Safety
/// `(ptr, len)` must describe a readable byte range.
#[no_mangle]
pub unsafe extern "C" fn get_raw(a1_ptr: *const u8, a1_len: usize) -> *mut u8 {
    let a1 = read_input(a1_ptr, a1_len);
    pack(SESSION.with(|s| s.borrow().get_raw(&a1)))
}

/// `get_values()` → JSON map of every set cell. See
/// [`SpreadsheetSession::get_values`].
#[no_mangle]
pub extern "C" fn get_values() -> *mut u8 {
    pack(SESSION.with(|s| s.borrow().get_values()))
}

// ── Cell display formats ─────────────────────────────────────────────
// An Excel-style format code per cell decides how its value reads.

/// `set_format(a1, code)` — set a cell's display format (empty `code` clears).
/// See [`SpreadsheetSession::set_format`].
///
/// # Safety
/// The `(ptr, len)` pairs must describe readable byte ranges (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn set_format(
    a1_ptr: *const u8,
    a1_len: usize,
    code_ptr: *const u8,
    code_len: usize,
) {
    let a1 = read_input(a1_ptr, a1_len);
    let code = read_input(code_ptr, code_len);
    SESSION.with(|s| s.borrow_mut().set_format(&a1, &code));
}

/// `get_format(a1)` → the cell's format code, or `""`. See
/// [`SpreadsheetSession::get_format`].
///
/// # Safety
/// `(ptr, len)` must describe a readable byte range.
#[no_mangle]
pub unsafe extern "C" fn get_format(a1_ptr: *const u8, a1_len: usize) -> *mut u8 {
    let a1 = read_input(a1_ptr, a1_len);
    pack(SESSION.with(|s| s.borrow().get_format(&a1)))
}

/// `get_display(a1)` → the cell's value rendered through its format (the display
/// string). See [`SpreadsheetSession::get_display`].
///
/// # Safety
/// `(ptr, len)` must describe a readable byte range.
#[no_mangle]
pub unsafe extern "C" fn get_display(a1_ptr: *const u8, a1_len: usize) -> *mut u8 {
    let a1 = read_input(a1_ptr, a1_len);
    pack(SESSION.with(|s| s.borrow().get_display(&a1)))
}

// ── Structural edits: insert / delete rows & columns ─────────────────
// 1-based `at`, `count` lines. The engine relocates cells and rewrites formula
// references; the formula echo stays in step. No return — the JS host re-reads
// via get_window / get_raw afterwards.

/// `insert_rows(at, count)`. See [`SpreadsheetSession::insert_rows`].
#[no_mangle]
pub extern "C" fn insert_rows(at: u32, count: u32) {
    SESSION.with(|s| s.borrow_mut().insert_rows(at, count));
}

/// `delete_rows(at, count)`. See [`SpreadsheetSession::delete_rows`].
#[no_mangle]
pub extern "C" fn delete_rows(at: u32, count: u32) {
    SESSION.with(|s| s.borrow_mut().delete_rows(at, count));
}

/// `insert_cols(at, count)`. See [`SpreadsheetSession::insert_cols`].
#[no_mangle]
pub extern "C" fn insert_cols(at: u32, count: u32) {
    SESSION.with(|s| s.borrow_mut().insert_cols(at, count));
}

/// `delete_cols(at, count)`. See [`SpreadsheetSession::delete_cols`].
#[no_mangle]
pub extern "C" fn delete_cols(at: u32, count: u32) {
    SESSION.with(|s| s.borrow_mut().delete_cols(at, count));
}

/// `fill(src, dst_start, dst_end)` — drag-fill: replicate the `src` cell across
/// the inclusive A1 rectangle `dst_start`..`dst_end`, shifting each copy's
/// relative references (absolute `$` refs pin), carrying the source's format,
/// clearing from an empty source. Malformed addresses are a no-op. The JS host
/// re-reads via `get_window` / `get_display_window` / `get_raw` afterwards. See
/// [`SpreadsheetSession::fill`].
///
/// # Safety
/// The three `(ptr, len)` pairs must describe readable byte ranges (see
/// [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn fill(
    src_ptr: *const u8,
    src_len: usize,
    dst_start_ptr: *const u8,
    dst_start_len: usize,
    dst_end_ptr: *const u8,
    dst_end_len: usize,
) {
    let src = read_input(src_ptr, src_len);
    let dst_start = read_input(dst_start_ptr, dst_start_len);
    let dst_end = read_input(dst_end_ptr, dst_end_len);
    SESSION.with(|s| s.borrow_mut().fill(&src, &dst_start, &dst_end));
}

/// `copy(start, end)` — copy the inclusive rectangle `start`..`end` into the
/// clipboard (a whole-block copy that pastes as a unit). The source is left
/// untouched; the buffer survives any number of pastes. See
/// [`SpreadsheetSession::copy`].
///
/// # Safety
/// Both `(ptr, len)` pairs must describe readable byte ranges (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn copy(
    start_ptr: *const u8,
    start_len: usize,
    end_ptr: *const u8,
    end_len: usize,
) {
    let start = read_input(start_ptr, start_len);
    let end = read_input(end_ptr, end_len);
    SESSION.with(|s| s.borrow_mut().copy(&start, &end));
}

/// `cut(start, end)` — like [`copy`] but a one-shot move: the paste that places
/// it clears the source it didn't overwrite and consumes the buffer. See
/// [`SpreadsheetSession::cut`].
///
/// # Safety
/// Both `(ptr, len)` pairs must describe readable byte ranges (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn cut(
    start_ptr: *const u8,
    start_len: usize,
    end_ptr: *const u8,
    end_len: usize,
) {
    let start = read_input(start_ptr, start_len);
    let end = read_input(end_ptr, end_len);
    SESSION.with(|s| s.borrow_mut().cut(&start, &end));
}

/// `paste(dst_start)` — paste the clipboard so its top-left lands at
/// `dst_start`. Returns `1` when applied, `0` for a no-op (empty clipboard,
/// malformed address, or off-grid). Unlike the string-returning exports this
/// returns the flag directly — no pointer to free. See
/// [`SpreadsheetSession::paste`].
///
/// # Safety
/// The `(ptr, len)` pair must describe a readable byte range (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn paste(dst_start_ptr: *const u8, dst_start_len: usize) -> i32 {
    let dst_start = read_input(dst_start_ptr, dst_start_len);
    if SESSION.with(|s| s.borrow_mut().paste(&dst_start)) {
        1
    } else {
        0
    }
}

/// `sort_range(start, end, key_col, ascending)` — reorder the rows of the
/// inclusive A1 rectangle `start`..`end` by the computed values in `key_col` (a
/// 1-based absolute column index inside the rectangle); `ascending` is a flag
/// (`0` = descending, non-zero = ascending). Each row moves as a record; moved
/// formulas have their relative references shifted with their row, formats ride
/// along. Returns `1` when a valid sort is applied (or the range was already
/// sorted), `0` for a malformed address / out-of-range `key_col` /
/// empty-single-row / oversized range. The JS host re-reads via `get_window`
/// afterwards. See [`SpreadsheetSession::sort_range`].
///
/// # Safety
/// Both `(ptr, len)` pairs must describe readable byte ranges (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn sort_range(
    start_ptr: *const u8,
    start_len: usize,
    end_ptr: *const u8,
    end_len: usize,
    key_col: u32,
    ascending: i32,
) -> i32 {
    let start = read_input(start_ptr, start_len);
    let end = read_input(end_ptr, end_len);
    if SESSION.with(|s| s.borrow_mut().sort_range(&start, &end, key_col, ascending != 0)) {
        1
    } else {
        0
    }
}

/// `find_all(query, in_formulas, match_case)` — locate cells whose text contains
/// `query`. `in_formulas`/`match_case` are flags (non-zero = search source / fold
/// case off). Returns a packed JSON string `{"matches":["A1",…]}` (the host reads
/// it via [`read_output`] and releases it with [`dealloc`], like any packed
/// string). An empty query → empty list. See [`SpreadsheetSession::find_all`].
///
/// # Safety
/// The `(ptr, len)` pair must describe a readable byte range (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn find_all(
    query_ptr: *const u8,
    query_len: usize,
    in_formulas: i32,
    match_case: i32,
) -> *mut u8 {
    let query = read_input(query_ptr, query_len);
    pack(SESSION.with(|s| s.borrow().find_all(&query, in_formulas != 0, match_case != 0)))
}

/// `replace_all(query, replacement, match_case)` — replace `query` with
/// `replacement` in the source of every matching cell (engine rewrites +
/// recomputes; the facade keeps its source echo in step). `match_case` is a flag
/// (0 folds case). Returns the count of cells changed as a flag-style i32; an
/// empty query is a no-op (0). See [`SpreadsheetSession::replace_all`].
///
/// # Safety
/// Both `(ptr, len)` pairs must describe readable byte ranges (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn replace_all(
    query_ptr: *const u8,
    query_len: usize,
    repl_ptr: *const u8,
    repl_len: usize,
    match_case: i32,
) -> i32 {
    let query = read_input(query_ptr, query_len);
    let repl = read_input(repl_ptr, repl_len);
    SESSION.with(|s| s.borrow_mut().replace_all(&query, &repl, match_case != 0)) as i32
}

// ── Multi-sheet workbook ─────────────────────────────────────────────
//
// Bare-A1 cell ops address the ACTIVE sheet; a formula may reference another
// (`=Summary!A1`). These manage the sheet set + the active sheet. The mutators
// return a flag-style i32 (1 success / 0 rejected); the host re-reads afterwards.

/// `sheet_names()` → a packed JSON object `{"sheets":["Sheet1",…],"active":0}`
/// (names in tab order + the active 0-based index). The host reads it via
/// [`read_output`] and releases it with [`dealloc`].
#[no_mangle]
pub extern "C" fn sheet_names() -> *mut u8 {
    pack(SESSION.with(|s| s.borrow().sheet_names()))
}

/// The active sheet's 0-based index.
#[no_mangle]
pub extern "C" fn active_sheet() -> u32 {
    SESSION.with(|s| s.borrow().active_sheet())
}

/// Switch the active sheet by 0-based `index` (1 success / 0 out-of-range).
#[no_mangle]
pub extern "C" fn set_active_sheet(index: u32) -> i32 {
    SESSION.with(|s| s.borrow_mut().set_active_sheet(index)) as i32
}

/// Add a new sheet named `name` and make it active (1 success / 0 empty-or-dup).
///
/// # Safety
/// The `(ptr, len)` pair must describe a readable byte range (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn add_sheet(name_ptr: *const u8, name_len: usize) -> i32 {
    let name = read_input(name_ptr, name_len);
    SESSION.with(|s| s.borrow_mut().add_sheet(&name)) as i32
}

/// Rename the sheet at `index` to `new_name` (1 success / 0 bad-index-or-name).
///
/// # Safety
/// The `(ptr, len)` pair must describe a readable byte range (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn rename_sheet(index: u32, name_ptr: *const u8, name_len: usize) -> i32 {
    let name = read_input(name_ptr, name_len);
    SESSION.with(|s| s.borrow_mut().rename_sheet(index, &name)) as i32
}

/// Delete the sheet at `index`; inbound refs → `#REF!` (1 success / 0 bad-index or
/// last-sheet).
#[no_mangle]
pub extern "C" fn delete_sheet(index: u32) -> i32 {
    SESSION.with(|s| s.borrow_mut().delete_sheet(index)) as i32
}

/// Move the sheet at `index` to 0-based `to_index`, clamped (1 success / 0 bad).
#[no_mangle]
pub extern "C" fn move_sheet(index: u32, to_index: u32) -> i32 {
    SESSION.with(|s| s.borrow_mut().move_sheet(index, to_index)) as i32
}

// ── Save / load (serialize) ──────────────────────────────────────────

/// `serialize()` → a packed JSON document holding the workbook's SOURCE (formula
/// text + typed literals) and per-cell formats — not the computed values, which
/// recompute on load. The host reads it via [`read_output`] and must release it
/// with [`dealloc`], like any packed string. See [`SpreadsheetSession::serialize`].
#[no_mangle]
pub extern "C" fn serialize() -> *mut u8 {
    pack(SESSION.with(|s| s.borrow().serialize()))
}

/// `deserialize(data)` — replace the workbook with a document produced by
/// [`serialize`]. Returns `1` on success, `0` if the data is malformed or an
/// unsupported version (the existing workbook is left untouched on failure).
/// Returns the flag directly — no pointer to free. See
/// [`SpreadsheetSession::deserialize`].
///
/// # Safety
/// The `(ptr, len)` pair must describe a readable byte range (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn deserialize(data_ptr: *const u8, data_len: usize) -> i32 {
    let data = read_input(data_ptr, data_len);
    if SESSION.with(|s| s.borrow_mut().deserialize(&data)) {
        1
    } else {
        0
    }
}

// ── Undo / redo (session history) ────────────────────────────────────
// All four take no arguments and return a flag directly (no string marshalling).

/// `undo()` — revert the most recent edit. Returns `1` if an edit was undone,
/// `0` if there was nothing to undo. The host re-reads the viewport afterwards.
/// See [`SpreadsheetSession::undo`].
#[no_mangle]
pub extern "C" fn undo() -> i32 {
    if SESSION.with(|s| s.borrow_mut().undo()) {
        1
    } else {
        0
    }
}

/// `redo()` — replay the most recently undone edit. Returns `1`/`0`. See
/// [`SpreadsheetSession::redo`].
#[no_mangle]
pub extern "C" fn redo() -> i32 {
    if SESSION.with(|s| s.borrow_mut().redo()) {
        1
    } else {
        0
    }
}

/// `can_undo()` → `1` if there is an edit to undo, else `0`. See
/// [`SpreadsheetSession::can_undo`].
#[no_mangle]
pub extern "C" fn can_undo() -> i32 {
    if SESSION.with(|s| s.borrow().can_undo()) {
        1
    } else {
        0
    }
}

/// `can_redo()` → `1` if there is an undone edit to redo, else `0`. See
/// [`SpreadsheetSession::can_redo`].
#[no_mangle]
pub extern "C" fn can_redo() -> i32 {
    if SESSION.with(|s| s.borrow().can_redo()) {
        1
    } else {
        0
    }
}

// ── Viewport primitive (virtualized infinite sheet) ──────────────────
// These take integer coordinates directly (no pointer marshalling), so a
// scrolling JS host can fetch just the visible window of an unbounded sheet.

/// `get_window(row0, col0, row1, col1)` → window JSON (1-based, inclusive). See
/// [`SpreadsheetSession::get_window`].
#[no_mangle]
pub extern "C" fn get_window(row0: u32, col0: u32, row1: u32, col1: u32) -> *mut u8 {
    pack(SESSION.with(|s| s.borrow().get_window(row0, col0, row1, col1)))
}

/// `get_display_window(row0, col0, row1, col1)` → display-window JSON (each cell
/// rendered through its format code; 1-based, inclusive). See
/// [`SpreadsheetSession::get_display_window`].
#[no_mangle]
pub extern "C" fn get_display_window(row0: u32, col0: u32, row1: u32, col1: u32) -> *mut u8 {
    pack(SESSION.with(|s| s.borrow().get_display_window(row0, col0, row1, col1)))
}

/// `used_range()` → data-extent JSON, or the literal `null`. See
/// [`SpreadsheetSession::used_range`].
#[no_mangle]
pub extern "C" fn used_range() -> *mut u8 {
    pack(SESSION.with(|s| s.borrow().used_range()))
}

/// `column_letters(index)` → `"A"`/`"AA"`/… for a 1-based column index. See
/// [`SpreadsheetSession::column_letters`].
#[no_mangle]
pub extern "C" fn column_letters(index: u32) -> *mut u8 {
    pack(SESSION.with(|s| s.borrow().column_letters(index)))
}

/// `current_revision()` → the per-edit revision clock, returned directly (it's a
/// plain integer, not a packed string). See
/// [`SpreadsheetSession::current_revision`].
#[no_mangle]
pub extern "C" fn current_revision() -> u64 {
    SESSION.with(|s| s.borrow().current_revision())
}

// ── Column widths & row heights ──────────────────────────────────────────
// Per-column / per-row sizes on the active sheet, returned/taken as `f64`
// directly (no packing). A returned `0.0` means "no custom size — host default".

/// `column_width(col)` → the active sheet's width for a 1-based `col` (`0.0` if
/// unset). See [`SpreadsheetSession::column_width`].
#[no_mangle]
pub extern "C" fn column_width(col: u32) -> f64 {
    SESSION.with(|s| s.borrow().column_width(col))
}

/// `row_height(row)` → the active sheet's height for a 1-based `row` (`0.0` if
/// unset).
#[no_mangle]
pub extern "C" fn row_height(row: u32) -> f64 {
    SESSION.with(|s| s.borrow().row_height(row))
}

/// `set_column_width(col, width)` → 1 if it changed, 0 if rejected (non-finite /
/// `≤ 0` width, `col == 0`).
#[no_mangle]
pub extern "C" fn set_column_width(col: u32, width: f64) -> i32 {
    SESSION.with(|s| s.borrow_mut().set_column_width(col, width)) as i32
}

/// `set_row_height(row, height)` → 1 if it changed, 0 if rejected.
#[no_mangle]
pub extern "C" fn set_row_height(row: u32, height: f64) -> i32 {
    SESSION.with(|s| s.borrow_mut().set_row_height(row, height)) as i32
}

/// `clear_column_width(col)` → 1 if a width was removed (back to the host
/// default), 0 otherwise.
#[no_mangle]
pub extern "C" fn clear_column_width(col: u32) -> i32 {
    SESSION.with(|s| s.borrow_mut().clear_column_width(col)) as i32
}

/// `clear_row_height(row)` → 1 if a height was removed, 0 otherwise.
#[no_mangle]
pub extern "C" fn clear_row_height(row: u32) -> i32 {
    SESSION.with(|s| s.borrow_mut().clear_row_height(row)) as i32
}

/// `column_widths(col0, col1)` → packed JSON array of the customized column
/// widths in `[col0, col1]`, e.g. `[{"col":3,"w":140.0}]` (sorted by column).
#[no_mangle]
pub extern "C" fn column_widths(col0: u32, col1: u32) -> *mut u8 {
    pack(SESSION.with(|s| s.borrow().column_widths(col0, col1)))
}

/// `row_heights(row0, row1)` → packed JSON array of the customized row heights in
/// `[row0, row1]`, e.g. `[{"row":2,"h":40.0}]` (sorted by row).
#[no_mangle]
pub extern "C" fn row_heights(row0: u32, row1: u32) -> *mut u8 {
    pack(SESSION.with(|s| s.borrow().row_heights(row0, row1)))
}

/// `changed_since(since)` → changed-cells JSON. See
/// [`SpreadsheetSession::changed_since`].
#[no_mangle]
pub extern "C" fn changed_since(since: u64) -> *mut u8 {
    pack(SESSION.with(|s| s.borrow().changed_since(since)))
}

// ---------------------------------------------------------------------------
// File open / save exports — bytes in, bytes out.
// ---------------------------------------------------------------------------
//
// These are the byte-oriented cousins of the string exports above. They let the
// JS host open a real spreadsheet file the user picked and download the current
// document as one — the whole point of routing every format through the one
// engine. The wiring is uniform across all five formats:
//
//   - **load_<fmt>(ptr, len) -> u32**: the host `alloc`s a buffer, writes the
//     file's raw bytes, and passes `(ptr, len)`. We read them as raw bytes
//     (NOT lossy UTF-8 — `.xlsx`/`.xls` are binary), hand them to the session,
//     and return `1` on success or `0` if the bytes aren't a readable file of
//     that format. A failed open leaves the current document untouched.
//   - **save_<fmt>() -> *mut u8**: serialize the current document to that
//     format's bytes and return them packed as `[len: u32 LE][bytes]` (freed by
//     the host with `dealloc(ptr, 4 + len)`), exactly like a string result —
//     `pack_bytes` is binary-safe, so a ZIP or OLE2 file survives the trip.
//
// `.xlsx` keeps live formulas; the others are lower-fidelity per `spreadsheet-io`.

/// Open `.xlsx` file bytes as the current document. Returns `1` on success, `0`
/// if the bytes are not a readable `.xlsx`. See [`SpreadsheetSession::load_xlsx_bytes`].
///
/// # Safety
/// `(ptr, len)` must describe a readable byte range (or `ptr` null with `len == 0`).
#[no_mangle]
pub unsafe extern "C" fn load_xlsx(ptr: *const u8, len: usize) -> u32 {
    let bytes = read_input_bytes(ptr, len);
    SESSION.with(|s| s.borrow_mut().load_xlsx_bytes(&bytes)) as u32
}

/// Save the current document to `.xlsx` file bytes, packed `[len][bytes]`.
#[no_mangle]
pub extern "C" fn save_xlsx() -> *mut u8 {
    pack_bytes(SESSION.with(|s| s.borrow().save_xlsx_bytes()))
}

/// Open legacy `.xls` (BIFF8) file bytes. Returns `1`/`0` like [`load_xlsx`].
///
/// # Safety
/// `(ptr, len)` must describe a readable byte range (or `ptr` null with `len == 0`).
#[no_mangle]
pub unsafe extern "C" fn load_xls(ptr: *const u8, len: usize) -> u32 {
    let bytes = read_input_bytes(ptr, len);
    SESSION.with(|s| s.borrow_mut().load_xls_bytes(&bytes)) as u32
}

/// Save the current document to legacy `.xls` bytes, packed `[len][bytes]`.
#[no_mangle]
pub extern "C" fn save_xls() -> *mut u8 {
    pack_bytes(SESSION.with(|s| s.borrow().save_xls_bytes()))
}

/// Open `.csv` file bytes. Returns `1`/`0` (`0` on invalid UTF-8). See
/// [`SpreadsheetSession::load_csv_bytes`].
///
/// # Safety
/// `(ptr, len)` must describe a readable byte range (or `ptr` null with `len == 0`).
#[no_mangle]
pub unsafe extern "C" fn load_csv(ptr: *const u8, len: usize) -> u32 {
    let bytes = read_input_bytes(ptr, len);
    SESSION.with(|s| s.borrow_mut().load_csv_bytes(&bytes)) as u32
}

/// Save the current document's first sheet to `.csv` bytes, packed `[len][bytes]`.
#[no_mangle]
pub extern "C" fn save_csv() -> *mut u8 {
    pack_bytes(SESSION.with(|s| s.borrow().save_csv_bytes()))
}

/// Open `.tsv` file bytes. Returns `1`/`0` like [`load_csv`].
///
/// # Safety
/// `(ptr, len)` must describe a readable byte range (or `ptr` null with `len == 0`).
#[no_mangle]
pub unsafe extern "C" fn load_tsv(ptr: *const u8, len: usize) -> u32 {
    let bytes = read_input_bytes(ptr, len);
    SESSION.with(|s| s.borrow_mut().load_tsv_bytes(&bytes)) as u32
}

/// Save the current document's first sheet to `.tsv` bytes, packed `[len][bytes]`.
#[no_mangle]
pub extern "C" fn save_tsv() -> *mut u8 {
    pack_bytes(SESSION.with(|s| s.borrow().save_tsv_bytes()))
}

/// Open `.json` file bytes (a top-level array of record objects → a table).
/// Returns `1`/`0` (`0` on malformed JSON — parsing is panic-free). See
/// [`SpreadsheetSession::load_json_bytes`].
///
/// # Safety
/// `(ptr, len)` must describe a readable byte range (or `ptr` null with `len == 0`).
#[no_mangle]
pub unsafe extern "C" fn load_json(ptr: *const u8, len: usize) -> u32 {
    let bytes = read_input_bytes(ptr, len);
    SESSION.with(|s| s.borrow_mut().load_json_bytes(&bytes)) as u32
}

/// Save the current document's first sheet to `.json` bytes (array of record
/// objects), packed `[len][bytes]`.
#[no_mangle]
pub extern "C" fn save_json() -> *mut u8 {
    pack_bytes(SESSION.with(|s| s.borrow().save_json_bytes()))
}

// ---------------------------------------------------------------------------
// Host-target tests: exercise the ABI exactly as the JS loader would, but in
// Rust (so they run under `cargo test` with no WASM toolchain). We drive the
// `(ptr, len)` protocol by hand to prove the marshalling and the alloc/dealloc
// pairing are sound.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests;
