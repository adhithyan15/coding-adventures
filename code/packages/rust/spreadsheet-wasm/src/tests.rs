use super::*;

/// Copy a Rust string into module memory via `alloc`, returning the
/// `(ptr, len)` the ABI expects — the JS `writeStr` in Rust.
fn put(s: &str) -> (*mut u8, usize) {
    let bytes = s.as_bytes();
    let ptr = alloc(bytes.len());
    // SAFETY: `alloc` reserved `bytes.len()` writable bytes at `ptr`.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len()) };
    (ptr, bytes.len())
}

/// Read a `[len][bytes]` result buffer and free it — the JS `readResult`.
fn take(ptr: *mut u8) -> String {
    // SAFETY: `ptr` points at a buffer produced by `pack`.
    unsafe {
        let len = u32::from_le_bytes([*ptr, *ptr.add(1), *ptr.add(2), *ptr.add(3)]) as usize;
        let bytes = std::slice::from_raw_parts(ptr.add(4), len).to_vec();
        dealloc(ptr, 4 + len);
        String::from_utf8(bytes).unwrap()
    }
}

fn set(a1: &str, raw: &str) -> String {
    let (ap, al) = put(a1);
    let (rp, rl) = put(raw);
    // SAFETY: both pairs come from `put`/`alloc`.
    let out = unsafe { set_cell(ap, al, rp, rl) };
    unsafe {
        dealloc(ap, al);
        dealloc(rp, rl);
    }
    take(out)
}

fn value(a1: &str) -> String {
    let (ap, al) = put(a1);
    let out = unsafe { get_value(ap, al) };
    unsafe { dealloc(ap, al) };
    take(out)
}

fn raw(a1: &str) -> String {
    let (ap, al) = put(a1);
    let out = unsafe { get_raw(ap, al) };
    unsafe { dealloc(ap, al) };
    take(out)
}

fn set_fmt(a1: &str, code: &str) {
    let (ap, al) = put(a1);
    let (cp, cl) = put(code);
    unsafe { set_format(ap, al, cp, cl) };
    unsafe {
        dealloc(ap, al);
        dealloc(cp, cl);
    }
}

fn display(a1: &str) -> String {
    let (ap, al) = put(a1);
    let out = unsafe { get_display(ap, al) };
    unsafe { dealloc(ap, al) };
    take(out)
}

fn format(a1: &str) -> String {
    let (ap, al) = put(a1);
    let out = unsafe { get_format(ap, al) };
    unsafe { dealloc(ap, al) };
    take(out)
}

#[test]
fn abi_cell_format_round_trip() {
    reset();
    set("A1", "1234.5");
    assert_eq!(display("A1"), "1234.5"); // General before any format
    set_fmt("A1", "#,##0.00");
    assert_eq!(format("A1"), "#,##0.00");
    assert_eq!(display("A1"), "1,234.50");
    set_fmt("A1", ""); // clear → back to General
    assert_eq!(format("A1"), "");
    assert_eq!(display("A1"), "1234.5");
}

#[test]
fn abi_round_trips_a_formula() {
    reset();
    assert_eq!(set("B1", "15"), r#"{"ok":true}"#);
    set("B2", "8");
    set("B3", "12");
    set("B4", "4");
    set("B5", "7");
    set("B6", "=SUM(B1:B5)");
    assert_eq!(value("B6"), r#"{"kind":"number","value":46.0}"#);
    assert_eq!(raw("B6"), "=SUM(B1:B5)");
    // Recalc on dependency change.
    set("B1", "115");
    assert_eq!(value("B6"), r#"{"kind":"number","value":146.0}"#);
}

#[test]
fn abi_insert_and_delete_rows() {
    reset();
    set("A1", "10");
    set("A2", "20");
    set("A3", "=SUM(A1:A2)");

    insert_rows(1, 1); // a blank row at the top — everything slides down
    assert_eq!(value("A2"), r#"{"kind":"number","value":10.0}"#); // was A1
    assert_eq!(value("A4"), r#"{"kind":"number","value":30.0}"#); // SUM moved
    assert_eq!(raw("A4"), "=SUM(A2:A3)"); // range rewritten

    delete_rows(1, 1); // remove the blank top row again
    assert_eq!(value("A1"), r#"{"kind":"number","value":10.0}"#);
    assert_eq!(value("A3"), r#"{"kind":"number","value":30.0}"#);
    assert_eq!(raw("A3"), "=SUM(A1:A2)");
}

#[test]
fn abi_fill_replicates_and_shifts() {
    reset();
    set("A1", "10");
    set("A2", "20");
    set("B1", "=A1*2"); // 20
    let (sp, sl) = put("B1");
    let (asp, asl) = put("B2");
    let (aep, ael) = put("B2");
    // SAFETY: all three pairs come from `put`/`alloc`.
    unsafe { fill(sp, sl, asp, asl, aep, ael) };
    unsafe {
        dealloc(sp, sl);
        dealloc(asp, asl);
        dealloc(aep, ael);
    }
    assert_eq!(value("B2"), r#"{"kind":"number","value":40.0}"#); // A2*2
    assert_eq!(raw("B2"), "=(A2*2)"); // echoed shifted source
}

#[test]
fn abi_get_values_and_reset() {
    reset();
    set("A1", "2");
    set("A2", "=A1*3");
    let vals = take(get_values());
    assert!(vals.contains(r#""A1":{"kind":"number","value":2.0}"#), "{vals}");
    assert!(vals.contains(r#""A2":{"kind":"number","value":6.0}"#), "{vals}");
    reset();
    assert_eq!(take(get_values()), "{}");
}

#[test]
fn abi_empty_and_null_inputs_are_safe() {
    reset();
    // Zero-length input → alloc returns null, read_input handles it.
    // SAFETY: null ptr with len 0 is the documented empty case.
    let out = unsafe { get_value(std::ptr::null(), 0) };
    // An empty A1 fails to parse → error object, not a crash.
    assert!(take(out).contains(r#""kind":"error""#));
    // dealloc(null, 0) is a no-op.
    unsafe { dealloc(std::ptr::null_mut(), 0) };
}

#[test]
fn abi_error_value_round_trips() {
    reset();
    set("A1", "=1/0");
    assert_eq!(value("A1"), r##"{"code":"#DIV/0!","kind":"error"}"##);
}

#[test]
fn abi_viewport_round_trips() {
    reset();
    set("A1", "15");
    set("B1", "3");
    set("C1", "=SUM(A1:B1)"); // 18

    // get_window over A1:C1 — integer coords passed straight through.
    let w = take(get_window(1, 1, 1, 3));
    assert!(w.contains(r#""rows":1"#) && w.contains(r#""cols":3"#), "{w}");
    assert!(w.contains(r#"{"kind":"number","value":18.0}"#), "{w}");

    // Display window: a formatted cell paints its rendered string.
    set_fmt("A1", "#,##0.00");
    let dw = take(get_display_window(1, 1, 1, 3));
    assert!(dw.contains(r#""cells""#) && dw.contains("15.00"), "{dw}");
    assert_eq!(take(get_display_window(0, 0, 5, 5)), r##"{"error":"#REF!"}"##);

    // used_range covers A1..C1.
    let u = take(used_range());
    assert!(u.contains(r#""minRow":1"#) && u.contains(r#""maxCol":3"#), "{u}");

    // column_letters beyond Z.
    assert_eq!(take(column_letters(27)), "AA");

    // revision clock + changed_since diff: editing A1 dirties A1 and its
    // dependent C1, but not B1.
    let snap = current_revision();
    set("A1", "100");
    let c = take(changed_since(snap));
    assert!(c.contains("\"A1\"") && c.contains("\"C1\""), "{c}");
    assert!(!c.contains("\"stale\""), "{c}");

    // A bad window surfaces an error object — never a panic/trap.
    assert_eq!(take(get_window(0, 0, 5, 5)), r##"{"error":"#REF!"}"##);
}

// -----------------------------------------------------------------------
// File open / save over the ABI (bytes in, bytes out).
// -----------------------------------------------------------------------

/// Copy raw bytes into module memory via `alloc` — the binary `put`, used
/// for file bytes (which are not necessarily UTF-8).
fn put_bytes(data: &[u8]) -> (*mut u8, usize) {
    let ptr = alloc(data.len());
    // SAFETY: `alloc` reserved `data.len()` writable bytes at `ptr`.
    unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len()) };
    (ptr, data.len())
}

/// Read a `[len][bytes]` result buffer as raw bytes and free it — the binary
/// `take`, used for saved file bytes.
fn take_bytes(ptr: *mut u8) -> Vec<u8> {
    // SAFETY: `ptr` points at a buffer produced by `pack_bytes`.
    unsafe {
        let len = u32::from_le_bytes([*ptr, *ptr.add(1), *ptr.add(2), *ptr.add(3)]) as usize;
        let bytes = std::slice::from_raw_parts(ptr.add(4), len).to_vec();
        dealloc(ptr, 4 + len);
        bytes
    }
}

#[test]
fn abi_xlsx_save_then_load_round_trips() {
    reset();
    set("A1", "10");
    set("A2", "20");
    set("A3", "=SUM(A1:A2)");
    // Save over the ABI → real .xlsx bytes (a ZIP: "PK").
    let bytes = take_bytes(save_xlsx());
    assert_eq!(&bytes[..2], b"PK");
    // Open them back through the ABI into a fresh document.
    reset();
    let (p, l) = put_bytes(&bytes);
    let ok = unsafe { load_xlsx(p, l) };
    unsafe { dealloc(p, l) };
    assert_eq!(ok, 1, "our own .xlsx must load");
    assert_eq!(value("A3"), r#"{"kind":"number","value":30.0}"#);
    assert_eq!(raw("A3"), "=SUM(A1:A2)"); // still a live formula
}

#[test]
fn abi_xls_bytes_are_binary_safe() {
    // The .xls magic starts with 0xD0 0xCF — a byte that lossy-UTF-8 reading
    // would corrupt. This proves the file path uses raw bytes, not `pack`.
    reset();
    set("A1", "42");
    let bytes = take_bytes(save_xls());
    assert_eq!(&bytes[..4], &[0xD0, 0xCF, 0x11, 0xE0]);
    reset();
    let (p, l) = put_bytes(&bytes);
    let ok = unsafe { load_xls(p, l) };
    unsafe { dealloc(p, l) };
    assert_eq!(ok, 1);
    assert_eq!(value("A1"), r#"{"kind":"number","value":42.0}"#);
}

#[test]
fn abi_csv_and_tsv_round_trip() {
    reset();
    set("A1", "region");
    set("B1", "sales");
    set("A2", "East");
    set("B2", "200");
    let csv = take_bytes(save_csv());
    assert_eq!(csv, b"region,sales\nEast,200");
    reset();
    let (p, l) = put_bytes(&csv);
    assert_eq!(unsafe { load_csv(p, l) }, 1);
    unsafe { dealloc(p, l) };
    assert_eq!(value("B2"), r#"{"kind":"number","value":200.0}"#);

    let tsv = take_bytes(save_tsv());
    assert_eq!(tsv, b"region\tsales\nEast\t200");
    reset();
    let (p, l) = put_bytes(&tsv);
    assert_eq!(unsafe { load_tsv(p, l) }, 1);
    unsafe { dealloc(p, l) };
    assert_eq!(value("A1"), r#"{"kind":"text","value":"region"}"#);
}

#[test]
fn abi_json_round_trips() {
    reset();
    let doc = br#"[{"region":"East","sales":200},{"region":"West","sales":340}]"#;
    let (p, l) = put_bytes(doc);
    assert_eq!(unsafe { load_json(p, l) }, 1);
    unsafe { dealloc(p, l) };
    assert_eq!(value("B3"), r#"{"kind":"number","value":340.0}"#);
    let out = take_bytes(save_json());
    assert_eq!(out, doc);
}

#[test]
fn abi_load_bad_file_returns_zero_and_preserves_document() {
    // A failed open returns 0 and must not clobber the open document.
    reset();
    set("A1", "keepme");
    let (p, l) = put_bytes(b"not a real file");
    assert_eq!(unsafe { load_xlsx(p, l) }, 0);
    assert_eq!(unsafe { load_xls(p, l) }, 0);
    unsafe { dealloc(p, l) };
    // Malformed JSON is panic-free → 0.
    let (jp, jl) = put_bytes(b"{not json");
    assert_eq!(unsafe { load_json(jp, jl) }, 0);
    unsafe { dealloc(jp, jl) };
    assert_eq!(value("A1"), r#"{"kind":"text","value":"keepme"}"#);
}
