//! Linear-memory WASM ABI over `engram-core-wasm`.
//!
//! This crate is the browser/Electron boundary for Engram. It deliberately
//! mirrors the repo's `spreadsheet-wasm` convention: all app behavior stays in
//! `engram-core-wasm` and below; this layer only owns `extern "C"` exports,
//! UTF-8 string marshalling, and one global session suitable for
//! `wasm32-unknown-unknown`.

use std::alloc::{alloc as raw_alloc, dealloc as raw_dealloc, Layout};
use std::cell::RefCell;

use engram_core_wasm::EngramSession;

thread_local! {
    static SESSION: RefCell<EngramSession> = RefCell::new(EngramSession::new());
}

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    let layout = match Layout::from_size_align(len, 1) {
        Ok(layout) => layout,
        Err(_) => return std::ptr::null_mut(),
    };
    unsafe { raw_alloc(layout) }
}

/// # Safety
/// `ptr` and `len` must exactly match a live allocation made by this module.
#[no_mangle]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    let layout = match Layout::from_size_align(len, 1) {
        Ok(layout) => layout,
        Err(_) => return,
    };
    unsafe { raw_dealloc(ptr, layout) };
}

unsafe fn read_input(ptr: *const u8, len: usize) -> String {
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    String::from_utf8_lossy(slice).into_owned()
}

unsafe fn read_bytes(ptr: *const u8, len: usize) -> Vec<u8> {
    if ptr.is_null() || len == 0 {
        return Vec::new();
    }
    unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec()
}

fn pack(value: String) -> *mut u8 {
    let bytes = value.into_bytes();
    let payload_len = bytes.len();
    let total = match payload_len.checked_add(4) {
        Some(total) => total,
        None => return std::ptr::null_mut(),
    };
    let layout = match Layout::from_size_align(total, 1) {
        Ok(layout) => layout,
        Err(_) => return std::ptr::null_mut(),
    };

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

#[no_mangle]
pub extern "C" fn reset() {
    SESSION.with(|session| *session.borrow_mut() = EngramSession::new());
}

#[no_mangle]
pub extern "C" fn reset_demo() {
    SESSION.with(|session| *session.borrow_mut() = EngramSession::new_demo());
}

#[no_mangle]
pub extern "C" fn demo_snapshot() -> *mut u8 {
    pack(EngramSession::demo_snapshot_json().to_string())
}

#[no_mangle]
pub extern "C" fn snapshot() -> *mut u8 {
    pack(SESSION.with(|session| session.borrow().snapshot()))
}

#[no_mangle]
pub extern "C" fn get_state() -> *mut u8 {
    snapshot()
}

/// # Safety
/// `snapshot_ptr` must point to `snapshot_len` readable bytes, or be null with
/// a zero length.
#[no_mangle]
pub unsafe extern "C" fn load_snapshot(snapshot_ptr: *const u8, snapshot_len: usize) -> *mut u8 {
    let snapshot_json = unsafe { read_input(snapshot_ptr, snapshot_len) };
    pack(SESSION.with(|session| session.borrow_mut().load_snapshot(&snapshot_json)))
}

/// # Safety
/// `command_ptr` must point to `command_len` readable bytes, or be null with a
/// zero length.
#[no_mangle]
pub unsafe extern "C" fn dispatch(command_ptr: *const u8, command_len: usize) -> *mut u8 {
    let command_json = unsafe { read_input(command_ptr, command_len) };
    pack(SESSION.with(|session| session.borrow_mut().dispatch(&command_json)))
}

/// # Safety
/// `deck_ptr` must point to `deck_len` readable bytes, or be null with a zero
/// length.
#[no_mangle]
pub unsafe extern "C" fn build_queue(deck_ptr: *const u8, deck_len: usize, now: u64) -> *mut u8 {
    let deck_id = unsafe { read_input(deck_ptr, deck_len) };
    pack(SESSION.with(|session| session.borrow().build_queue(&deck_id, now)))
}

/// # Safety
/// `deck_ptr` must point to `deck_len` readable bytes, or be null with a zero
/// length.
#[no_mangle]
pub unsafe extern "C" fn get_deck_stats(deck_ptr: *const u8, deck_len: usize, now: u64) -> *mut u8 {
    let deck_id = unsafe { read_input(deck_ptr, deck_len) };
    pack(SESSION.with(|session| session.borrow().deck_stats(&deck_id, now)))
}

/// # Safety
/// `deck_ptr` must point to `deck_len` readable bytes, or be null with a zero
/// length.
#[no_mangle]
pub unsafe extern "C" fn empty_filtered_deck(deck_ptr: *const u8, deck_len: usize) -> *mut u8 {
    let deck_id = unsafe { read_input(deck_ptr, deck_len) };
    pack(SESSION.with(|session| session.borrow_mut().empty_filtered_deck(&deck_id)))
}

/// # Safety
/// The deck and query `(ptr, len)` pairs must point to readable bytes, or be
/// null with zero length.
#[no_mangle]
pub unsafe extern "C" fn rebuild_filtered_deck(
    deck_ptr: *const u8,
    deck_len: usize,
    query_ptr: *const u8,
    query_len: usize,
    limit: usize,
    reschedule: bool,
    rebuilt_at: u64,
) -> *mut u8 {
    let deck_id = unsafe { read_input(deck_ptr, deck_len) };
    let query = unsafe { read_input(query_ptr, query_len) };
    pack(SESSION.with(|session| {
        session
            .borrow_mut()
            .rebuild_filtered_deck(&deck_id, &query, limit, reschedule, rebuilt_at)
    }))
}

#[no_mangle]
pub extern "C" fn session_progress() -> *mut u8 {
    pack(SESSION.with(|session| session.borrow().session_progress()))
}

/// # Safety
/// `deck_ptr` must point to `deck_len` readable bytes, or be null with a zero
/// length.
#[no_mangle]
pub unsafe extern "C" fn review_history(
    deck_ptr: *const u8,
    deck_len: usize,
    reviewed_after: u64,
    reviewed_before: u64,
) -> *mut u8 {
    let deck_id = unsafe { read_input(deck_ptr, deck_len) };
    pack(SESSION.with(|session| {
        session
            .borrow()
            .review_history(&deck_id, reviewed_after, reviewed_before)
    }))
}

/// # Safety
/// `query_ptr` must point to `query_len` readable bytes, or be null with a zero
/// length.
#[no_mangle]
pub unsafe extern "C" fn search_cards(query_ptr: *const u8, query_len: usize, now: u64) -> *mut u8 {
    let query = unsafe { read_input(query_ptr, query_len) };
    pack(SESSION.with(|session| session.borrow().search_cards(&query, now)))
}

/// # Safety
/// `deck_ptr` must point to `deck_len` readable bytes, or be null with a zero
/// length.
#[no_mangle]
pub unsafe extern "C" fn engram_app_props(
    deck_ptr: *const u8,
    deck_len: usize,
    now: u64,
) -> *mut u8 {
    let deck_id = unsafe { read_input(deck_ptr, deck_len) };
    pack(SESSION.with(|session| session.borrow().engram_app_props(&deck_id, now)))
}

/// # Safety
/// `query_ptr` must point to `query_len` readable bytes, or be null with a zero
/// length.
#[no_mangle]
pub unsafe extern "C" fn engram_browser_props(
    query_ptr: *const u8,
    query_len: usize,
    now: u64,
) -> *mut u8 {
    let query = unsafe { read_input(query_ptr, query_len) };
    pack(SESSION.with(|session| session.borrow().engram_browser_props(&query, now)))
}

/// # Safety
/// The event and deck `(ptr, len)` pairs must point to readable bytes, or be
/// null with zero length.
#[no_mangle]
pub unsafe extern "C" fn handle_engram_app_event(
    event_ptr: *const u8,
    event_len: usize,
    deck_ptr: *const u8,
    deck_len: usize,
    now: u64,
) -> *mut u8 {
    let event = unsafe { read_input(event_ptr, event_len) };
    let deck_id = unsafe { read_input(deck_ptr, deck_len) };
    pack(SESSION.with(|session| {
        session
            .borrow_mut()
            .handle_engram_app_event(&event, &deck_id, now)
    }))
}

#[no_mangle]
pub extern "C" fn export_anki_apkg() -> *mut u8 {
    pack(SESSION.with(|session| session.borrow().export_anki_apkg()))
}

/// # Safety
/// `data_ptr` must point to `data_len` readable bytes, or be null with a zero
/// length.
#[no_mangle]
pub unsafe extern "C" fn merge_anki_apkg(data_ptr: *const u8, data_len: usize) -> *mut u8 {
    let bytes = unsafe { read_bytes(data_ptr, data_len) };
    pack(SESSION.with(|session| session.borrow_mut().merge_anki_apkg(&bytes)))
}

#[cfg(test)]
mod tests;
