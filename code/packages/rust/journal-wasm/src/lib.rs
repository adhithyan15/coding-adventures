//! Linear-memory WASM ABI over the **pure `journal-core` engine** (J2b of #14416).
//!
//! This is the JavaScript boundary for Journal: the web build, Electron, and the
//! Mosaic `journal-app`. It follows the repo's `*-wasm` convention, the same one
//! `task-wasm` uses:
//!
//! ```text
//!   JS                                   wasm linear memory
//!   ──                                   ──────────────────
//!   ptr = alloc(len); write UTF-8 JSON ─▶ [ JSON bytes … ]
//!   out = search(ptr, len)             ─▶ journal-core runs
//!   read [u32 LE len][UTF-8 JSON]      ◀─ out
//!   dealloc(ptr, len); dealloc(out, 4 + len)
//! ```
//!
//! It holds **one** `JournalState` for the page, and adds **no model logic**: every
//! rule lives in `journal-core`. This crate parses JSON, calls the engine, and
//! serialises the answer — nothing else.
//!
//! ## Nothing traps the boundary
//!
//! Every export returns a JSON envelope — `{"ok":true}`, `{"ok":true,"data":…}`, or
//! `{"ok":false,"error":…,"code":…}` — for success, a rejected command, a parse
//! failure, or a call before the state exists alike. A trap would kill the wasm
//! instance and every unsaved keystroke with it; an envelope is just a value the
//! host can show.
//!
//! ## `load` validates
//!
//! Deserialising checks only a snapshot's *shape*. `load` also runs
//! `JournalState::validate`, and keeps the current state unless both pass — the
//! loader obligation `code/specs/journal-core.md` records. See
//! `code/specs/journal-wasm.md` for the full contract.

use std::alloc::{alloc as raw_alloc, dealloc as raw_dealloc, Layout};
use std::cell::RefCell;

use journal_core::projections::{month_activity, on_this_day, search, tag_counts, timeline};
use journal_core::{
    apply, is_valid_id, Command, Date, EntryFilter, EntryId, JournalId, JournalState, OpError,
};
use serde::{Deserialize, Serialize};

thread_local! {
    /// The page's journal. `None` until the host calls `init` or `load`: there is
    /// no sensible default journal to invent, because its id must be host-minted.
    static STATE: RefCell<Option<JournalState>> = const { RefCell::new(None) };
}

// ── linear-memory plumbing (repo-standard, identical to task-wasm) ──────────────

/// Allocate `len` bytes for the host to write an argument into.
#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    match Layout::from_size_align(len, 1) {
        // SAFETY: the layout has a non-zero size, which is all `alloc` requires.
        Ok(layout) => unsafe { raw_alloc(layout) },
        Err(_) => std::ptr::null_mut(),
    }
}

/// Free memory previously returned by [`alloc`] or by an export.
///
/// # Safety
/// `ptr`/`len` must exactly match a live allocation made by this module.
#[no_mangle]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    if let Ok(layout) = Layout::from_size_align(len, 1) {
        // SAFETY: the caller guarantees `ptr` came from this module with this layout.
        unsafe { raw_dealloc(ptr, layout) };
    }
}

/// Read the host's argument as UTF-8 (lossily: a stray invalid byte becomes U+FFFD
/// and then, typically, a parse error envelope — never undefined behaviour).
///
/// # Safety
/// `ptr` must point to `len` readable bytes, or be null with a zero length.
unsafe fn read_input(ptr: *const u8, len: usize) -> String {
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    // SAFETY: the caller guarantees `ptr` addresses `len` readable bytes.
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    String::from_utf8_lossy(slice).into_owned()
}

/// Pack a string as `[u32 little-endian length][UTF-8 bytes]` in a fresh allocation.
/// Returns null if the payload cannot be described by a `u32` or allocation fails.
fn pack(value: String) -> *mut u8 {
    let bytes = value.into_bytes();
    let payload_len = bytes.len();
    let Ok(prefix) = u32::try_from(payload_len) else {
        return std::ptr::null_mut();
    };
    let Some(total) = payload_len.checked_add(4) else {
        return std::ptr::null_mut();
    };
    let Ok(layout) = Layout::from_size_align(total, 1) else {
        return std::ptr::null_mut();
    };
    // SAFETY: `layout` is non-zero-sized; we write exactly `total` bytes into the
    // fresh allocation, from buffers of the stated lengths.
    unsafe {
        let ptr = raw_alloc(layout);
        if ptr.is_null() {
            return ptr;
        }
        std::ptr::copy_nonoverlapping(prefix.to_le_bytes().as_ptr(), ptr, 4);
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.add(4), payload_len);
        ptr
    }
}

// ── envelopes ───────────────────────────────────────────────────────────────────

/// A stable, camelCase name for each `OpError` variant. Hosts branch on this; the
/// human-readable `error` string may be reworded freely.
fn op_code(err: &OpError) -> &'static str {
    match err {
        OpError::JournalNotFound(_) => "journalNotFound",
        OpError::EntryNotFound(_) => "entryNotFound",
        OpError::DuplicateId(_) => "duplicateId",
        OpError::InvalidId => "invalidId",
        OpError::TooManyJournals => "tooManyJournals",
        OpError::IdMismatch(_) => "idMismatch",
        OpError::DuplicateJournalName(_) => "duplicateJournalName",
        OpError::EmptyJournalName => "emptyJournalName",
        OpError::InvalidJournalName => "invalidJournalName",
        OpError::TitleTooLong => "titleTooLong",
        OpError::BodyTooLarge => "bodyTooLarge",
        OpError::InvalidTag { .. } => "invalidTag",
        OpError::LastJournal => "lastJournal",
        OpError::MoveTargetIsDeleted => "moveTargetIsDeleted",
    }
}

fn ok() -> String {
    r#"{"ok":true}"#.to_string()
}

fn ok_data<T: Serialize>(value: &T) -> String {
    serde_json::json!({ "ok": true, "data": value }).to_string()
}

fn fail(code: &str, error: &str) -> String {
    serde_json::json!({ "ok": false, "error": error, "code": code }).to_string()
}

fn op_fail(err: &OpError) -> String {
    fail(op_code(err), &err.to_string())
}

fn uninitialised() -> String {
    fail("uninitialised", "call init or load first")
}

/// A parse-failure envelope that says *where* the input broke, never *what* it
/// said. serde_json's own message quotes the offending value — unbounded in
/// length, and unescaped for an unknown enum tag — so repeating it would let a
/// hostile snapshot put a megabyte, or a newline and a terminal escape, into a
/// host's log. The category and position are enough to debug a file.
fn parse_fail(e: &serde_json::Error) -> String {
    let kind = match e.classify() {
        serde_json::error::Category::Io => "io",
        serde_json::error::Category::Syntax => "syntax",
        serde_json::error::Category::Data => "data",
        serde_json::error::Category::Eof => "eof",
    };
    fail(
        "parse",
        &format!(
            "parse error ({kind}) at line {} column {}",
            e.line(),
            e.column()
        ),
    )
}

/// Parse `json` as `A`. An empty argument parses as `{}` so optional-only inputs
/// (a filter with nothing set) can be sent as nothing at all.
fn parse<A: for<'de> Deserialize<'de>>(json: &str) -> Result<A, String> {
    let text = if json.trim().is_empty() { "{}" } else { json };
    serde_json::from_str(text).map_err(|e| parse_fail(&e))
}

/// Run a read-only query against the state.
fn read(f: impl FnOnce(&JournalState) -> String) -> String {
    STATE.with(|s| match s.borrow().as_ref() {
        Some(state) => f(state),
        None => uninitialised(),
    })
}

/// Parse an argument and run a query with it.
fn query<A, F>(json: &str, f: F) -> String
where
    A: for<'de> Deserialize<'de>,
    F: FnOnce(&JournalState, A) -> String,
{
    match parse::<A>(json) {
        Ok(args) => read(|state| f(state, args)),
        Err(envelope) => envelope,
    }
}

// ── argument shapes ─────────────────────────────────────────────────────────────

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InitArgs {
    journal_id: JournalId,
    name: String,
    #[serde(default)]
    now_ms: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApplyArgs {
    command: Command,
    #[serde(default)]
    now_ms: u64,
}

#[derive(Deserialize)]
struct IdArgs {
    id: EntryId,
}

#[derive(Deserialize)]
struct OnThisDayArgs {
    today: Date,
    #[serde(default)]
    filter: EntryFilter,
}

#[derive(Deserialize)]
struct SearchArgs {
    query: String,
    #[serde(default)]
    filter: EntryFilter,
}

#[derive(Deserialize)]
struct MonthArgs {
    year: i32,
    month: u32,
    #[serde(default)]
    filter: EntryFilter,
}

/// One entry as the TypeScript Journal stored it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyEntry {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    content: String,
    /// Kept as a string so one impossible date skips one row instead of failing
    /// the whole file at parse time.
    created_at: String,
    #[serde(default)]
    updated_at: u64,
}

#[derive(Deserialize)]
struct ImportArgs {
    journal: JournalId,
    entries: Vec<LegacyEntry>,
}

#[derive(Serialize)]
struct Skipped {
    index: usize,
    code: &'static str,
}

#[derive(Serialize)]
struct ImportReport {
    imported: usize,
    skipped: Vec<Skipped>,
}

// ── lifecycle ───────────────────────────────────────────────────────────────────

/// Start a fresh journal store with one journal, replacing any state.
///
/// # Safety
/// `ptr`/`len` must describe a readable buffer (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn init(ptr: *const u8, len: usize) -> *mut u8 {
    let json = unsafe { read_input(ptr, len) };
    pack(init_json(&json))
}

fn init_json(json: &str) -> String {
    let args = match parse::<InitArgs>(json) {
        Ok(a) => a,
        Err(envelope) => return envelope,
    };
    match JournalState::new(args.journal_id, args.name, args.now_ms) {
        Ok(state) => {
            STATE.with(|s| *s.borrow_mut() = Some(state));
            ok()
        }
        Err(e) => op_fail(&e),
    }
}

/// Replace the state with a snapshot — only if it parses **and** validates.
///
/// # Safety
/// `ptr`/`len` must describe a readable buffer (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn load(ptr: *const u8, len: usize) -> *mut u8 {
    let json = unsafe { read_input(ptr, len) };
    pack(load_json(&json))
}

fn load_json(json: &str) -> String {
    let state: JournalState = match serde_json::from_str(json) {
        Ok(s) => s,
        Err(e) => return parse_fail(&e),
    };
    if let Err(e) = state.validate() {
        return op_fail(&e);
    }
    STATE.with(|s| *s.borrow_mut() = Some(state));
    ok()
}

/// The whole state as raw JSON (not an envelope), for host-owned persistence;
/// `null` before `init`/`load`.
#[no_mangle]
pub extern "C" fn snapshot() -> *mut u8 {
    pack(snapshot_json())
}

fn snapshot_json() -> String {
    STATE.with(|s| serde_json::to_string(&*s.borrow()).unwrap_or_else(|_| "null".to_string()))
}

// ── commands ────────────────────────────────────────────────────────────────────

/// Apply one `journal-core` command. Exported to wasm as `apply` (the Rust name
/// differs only to avoid shadowing `journal_core::apply`).
///
/// # Safety
/// `ptr`/`len` must describe a readable buffer (see [`read_input`]).
#[export_name = "apply"]
pub unsafe extern "C" fn apply_command(ptr: *const u8, len: usize) -> *mut u8 {
    let json = unsafe { read_input(ptr, len) };
    pack(apply_json(&json))
}

fn apply_json(json: &str) -> String {
    let args = match parse::<ApplyArgs>(json) {
        Ok(a) => a,
        Err(envelope) => return envelope,
    };
    STATE.with(|s| match s.borrow_mut().as_mut() {
        Some(state) => match apply(state, args.command, args.now_ms) {
            Ok(()) => ok(),
            Err(e) => op_fail(&e),
        },
        None => uninitialised(),
    })
}

/// Import the TypeScript Journal's stored `Entry[]`, skipping (and reporting) rows
/// the core refuses.
///
/// # Safety
/// `ptr`/`len` must describe a readable buffer (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn import_legacy(ptr: *const u8, len: usize) -> *mut u8 {
    let json = unsafe { read_input(ptr, len) };
    pack(import_json(&json))
}

fn import_json(json: &str) -> String {
    let args = match parse::<ImportArgs>(json) {
        Ok(a) => a,
        Err(envelope) => return envelope,
    };
    STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(state) = guard.as_mut() else {
            return uninitialised();
        };
        // Check the id before an error can echo it (journal-core's rule for every
        // lookup: an id that was never validated must not reach a "not found").
        if !is_valid_id(args.journal.as_str()) {
            return op_fail(&OpError::InvalidId);
        }
        if state.journal(&args.journal).is_none() {
            return op_fail(&OpError::JournalNotFound(args.journal));
        }
        let mut report = ImportReport {
            imported: 0,
            skipped: Vec::new(),
        };
        for (index, row) in args.entries.into_iter().enumerate() {
            let Some(date) = Date::parse_iso(&row.created_at) else {
                report.skipped.push(Skipped {
                    index,
                    code: "invalidDate",
                });
                continue;
            };
            let cmd = Command::CreateEntry {
                id: EntryId::from_raw(row.id),
                journal: args.journal.clone(),
                date,
                title: row.title,
                body: row.content,
            };
            // `now_ms = updatedAt` sets both instants to the only one the TS app
            // recorded.
            match apply(state, cmd, row.updated_at) {
                Ok(()) => report.imported += 1,
                Err(e) => report.skipped.push(Skipped {
                    index,
                    code: op_code(&e),
                }),
            }
        }
        ok_data(&report)
    })
}

// ── queries ─────────────────────────────────────────────────────────────────────

/// Every journal, alphabetical by name (case-insensitively), for a picker.
#[no_mangle]
pub extern "C" fn journals() -> *mut u8 {
    pack(journals_json())
}

fn journals_json() -> String {
    read(|state| {
        let mut list: Vec<_> = state.journals.values().collect();
        list.sort_by_cached_key(|j| (j.name.to_lowercase(), j.id.clone()));
        ok_data(&list)
    })
}

/// One entry by id.
///
/// # Safety
/// `ptr`/`len` must describe a readable buffer (see [`read_input`]).
#[no_mangle]
pub unsafe extern "C" fn entry(ptr: *const u8, len: usize) -> *mut u8 {
    let json = unsafe { read_input(ptr, len) };
    pack(entry_json(&json))
}

fn entry_json(json: &str) -> String {
    query(json, |state, args: IdArgs| match state.entry(&args.id) {
        _ if !is_valid_id(args.id.as_str()) => op_fail(&OpError::InvalidId),
        Some(e) => ok_data(e),
        None => op_fail(&OpError::EntryNotFound(args.id)),
    })
}

/// Define a query export whose argument is a JSON value of type `$args`, plus the
/// natively-testable `$json` function behind it. The wasm symbol is `$export`; the
/// Rust names carry an `_export` suffix only so they do not shadow the
/// `journal_core::projections` functions they call.
macro_rules! query_export {
    ($(#[$doc:meta])* $export:literal, $name:ident, $json:ident, $args:ty, $f:expr) => {
        $(#[$doc])*
        ///
        /// # Safety
        /// `ptr`/`len` must describe a readable buffer (see [`read_input`]).
        #[export_name = $export]
        pub unsafe extern "C" fn $name(ptr: *const u8, len: usize) -> *mut u8 {
            let json = unsafe { read_input(ptr, len) };
            pack($json(&json))
        }

        fn $json(json: &str) -> String {
            query(json, $f)
        }
    };
}

query_export!(
    /// Entries grouped by day, newest first.
    "timeline",
    timeline_export,
    timeline_json,
    EntryFilter,
    |state, f: EntryFilter| ok_data(&timeline(state, &f))
);

query_export!(
    /// Entries from this month and day in earlier years.
    "on_this_day",
    on_this_day_export,
    on_this_day_json,
    OnThisDayArgs,
    |state, a: OnThisDayArgs| ok_data(&on_this_day(state, a.today, &a.filter))
);

query_export!(
    /// Ranked full-text search.
    "search",
    search_export,
    search_json,
    SearchArgs,
    |state, a: SearchArgs| ok_data(&search(state, &a.query, &a.filter))
);

query_export!(
    /// Every tag with its entry count.
    "tag_counts",
    tag_counts_export,
    tag_counts_json,
    EntryFilter,
    |state, f: EntryFilter| ok_data(&tag_counts(state, &f))
);

query_export!(
    /// Days of a month that have entries.
    "month_activity",
    month_activity_export,
    month_activity_json,
    MonthArgs,
    |state, a: MonthArgs| ok_data(&month_activity(state, a.year, a.month, &a.filter))
);

/// Drop the state (tests and "sign out" flows). The host must `init` or `load`
/// again before anything else succeeds.
#[no_mangle]
pub extern "C" fn reset() {
    STATE.with(|s| *s.borrow_mut() = None);
}

#[cfg(test)]
mod tests;
