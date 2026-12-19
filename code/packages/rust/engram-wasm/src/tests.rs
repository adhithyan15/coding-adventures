use super::*;

const NOW: u64 = 1_700_000_000_000;

fn put(value: &str) -> (*mut u8, usize) {
    let bytes = value.as_bytes();
    let ptr = alloc(bytes.len());
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len()) };
    (ptr, bytes.len())
}

fn take(ptr: *mut u8) -> String {
    unsafe {
        let len = u32::from_le_bytes([*ptr, *ptr.add(1), *ptr.add(2), *ptr.add(3)]) as usize;
        let bytes = std::slice::from_raw_parts(ptr.add(4), len).to_vec();
        dealloc(ptr, 4 + len);
        String::from_utf8(bytes).unwrap()
    }
}

/// The export payload is base64 now, not an array of decimal numbers.
///
/// Parsed properly rather than by string-slicing: the previous form
/// scanned for `"apkg":[` and the next `]`, which only worked because the
/// payload happened to be the last array in the response.
fn apkg_bytes(raw: &str) -> Vec<u8> {
    let prefix = r#""apkg":""#;
    let start = raw.find(prefix).unwrap() + prefix.len();
    let end = raw[start..].find('"').unwrap() + start;
    // No escaping to worry about: base64's alphabet is
    // `A-Za-z0-9+/=`, none of which JSON escapes.
    coding_adventures_base64::decode(
        &raw[start..end],
        &coding_adventures_base64::STANDARD,
    )
    .unwrap()
}

fn call_str1(f: unsafe extern "C" fn(*const u8, usize) -> *mut u8, value: &str) -> String {
    let (ptr, len) = put(value);
    let out = unsafe { f(ptr, len) };
    unsafe { dealloc(ptr, len) };
    take(out)
}

fn call_deck_now(
    f: unsafe extern "C" fn(*const u8, usize, u64) -> *mut u8,
    deck_id: &str,
    now: u64,
) -> String {
    let (ptr, len) = put(deck_id);
    let out = unsafe { f(ptr, len, now) };
    unsafe { dealloc(ptr, len) };
    take(out)
}

fn call_rebuild_filtered_deck(
    deck_id: &str,
    query: &str,
    limit: usize,
    reschedule: bool,
    rebuilt_at: u64,
) -> String {
    let (deck_ptr, deck_len) = put(deck_id);
    let (query_ptr, query_len) = put(query);
    let out = unsafe {
        rebuild_filtered_deck(
            deck_ptr, deck_len, query_ptr, query_len, limit, reschedule, rebuilt_at,
        )
    };
    unsafe {
        dealloc(deck_ptr, deck_len);
        dealloc(query_ptr, query_len);
    }
    take(out)
}

fn load_fixture() {
    reset();
    let snapshot = r#"{
        "decks": [{"id":"deck","name":"Tamil","description":"Script","createdAt":1700000000000}],
        "noteTypes": [],
        "notes": [],
        "cards": [{"id":"card","deckId":"deck","front":"letter-a","back":"a","createdAt":1700000000000}],
        "cardProgress": [],
        "sessions": [],
        "reviews": [],
        "activeSession": null
    }"#;
    let loaded = call_str1(load_snapshot, snapshot);
    assert!(loaded.contains(r#""ok":true"#), "{loaded}");
}

#[test]
fn abi_snapshot_load_and_dispatch_round_trip() {
    load_fixture();
    let queue = r#"{
        "type": "startSession",
        "sessionId": "session",
        "deckId": "deck",
        "queue": [{"id":"card","deckId":"deck","front":"letter-a","back":"a","createdAt":1700000000000}],
        "startedAt": 1700000000000
    }"#;
    let started = call_str1(dispatch, queue);
    assert!(started.contains(r#""ok":true"#), "{started}");
    assert!(started.contains(r#""activeSession""#), "{started}");

    let snap = take(snapshot());
    assert!(snap.contains(r#""state""#), "{snap}");
    assert!(snap.contains(r#""sessionId":"session""#), "{snap}");
}

#[test]
fn abi_app_props_expose_mosaic_slot_names() {
    load_fixture();
    let props = call_deck_now(engram_app_props, "deck", NOW);

    assert!(props.contains(r#""ok":true"#), "{props}");
    assert!(props.contains(r#""app-title":"Engram""#), "{props}");
    assert!(props.contains(r#""deck-name":"Tamil""#), "{props}");
    assert!(
        props.contains(r#""deck-options-bury-new-siblings-value":true"#),
        "{props}"
    );
    assert!(
        props.contains(r#""browser-result-card-ids":["card"]"#),
        "{props}"
    );
}

#[test]
fn abi_demo_session_exposes_lit_up_app_props() {
    reset_demo();

    let snapshot = take(demo_snapshot());
    assert!(snapshot.contains(r#""id": "tamil-script""#), "{snapshot}");
    assert!(snapshot.contains("Tamil::Script and Roots"), "{snapshot}");

    let props = call_deck_now(engram_app_props, "", NOW);
    assert!(props.contains(r#""ok":true"#), "{props}");
    assert!(
        props.contains(r#""deck-name":"Tamil::Script and Roots""#),
        "{props}"
    );
    assert!(props.contains(r#""deck-total-value":"2""#), "{props}");
    assert!(
        props.contains(r#""collection-note-count-value":"5""#),
        "{props}"
    );
    // [ name, due, new ] per deck -- only Tamil has anything due, so only
    // its row carries a due count.
    assert!(
        props.contains(
            r#""deck-rows":[["Tamil::Script and Roots","1 due","1 new"],["Hindi::Devanagari","","1 new"],["Kannada::Script","","1 new"],["Spanish::Latin Roots","","1 new"]]"#
        ),
        "{props}"
    );
    assert!(
        props.contains(
            r#""browser-result-card-ids":["card-tamil-amma","card-tamil-uyir","card-hindi-namaste","card-kannada-amma","card-spanish-hablar"]"#
        ),
        "{props}"
    );
}

#[test]
fn abi_filtered_deck_exports_rebuild_and_empty() {
    reset();
    let snapshot = r#"{
        "decks": [
            {"id":"deck","name":"Tamil","description":"Script","createdAt":1700000000000},
            {"id":"filtered","name":"Filtered::Today","description":"Custom study","createdAt":1700000000000}
        ],
        "noteTypes": [],
        "notes": [],
        "cards": [{"id":"card","deckId":"deck","front":"letter-a","back":"a","createdAt":1700000000000}],
        "cardProgress": [],
        "sessions": [],
        "reviews": [],
        "activeSession": null
    }"#;
    let loaded = call_str1(load_snapshot, snapshot);
    assert!(loaded.contains(r#""ok":true"#), "{loaded}");

    let rebuilt = call_rebuild_filtered_deck("filtered", "deck:Tamil", 5, false, NOW);
    assert!(rebuilt.contains(r#""ok":true"#), "{rebuilt}");
    assert!(rebuilt.contains(r#""deckId":"filtered""#), "{rebuilt}");
    assert!(rebuilt.contains(r#""originalDeckId":"deck""#), "{rebuilt}");

    let emptied = call_str1(empty_filtered_deck, "filtered");
    assert!(emptied.contains(r#""ok":true"#), "{emptied}");
    assert!(emptied.contains(r#""deckId":"deck""#), "{emptied}");
}

#[test]
fn abi_handle_app_event_returns_updated_props() {
    load_fixture();
    let queue = r#"{
        "type": "startSession",
        "sessionId": "session",
        "deckId": "deck",
        "queue": [{"id":"card","deckId":"deck","front":"letter-a","back":"a","createdAt":1700000000000}],
        "startedAt": 1700000000000
    }"#;
    call_str1(dispatch, queue);

    let (event_ptr, event_len) = put("onReveal");
    let (deck_ptr, deck_len) = put("deck");
    let revealed =
        unsafe { handle_engram_app_event(event_ptr, event_len, deck_ptr, deck_len, NOW) };
    unsafe {
        dealloc(event_ptr, event_len);
        dealloc(deck_ptr, deck_len);
    }
    let revealed = take(revealed);

    assert!(revealed.contains(r#""event":"onReveal""#), "{revealed}");
    assert!(revealed.contains(r#""answer-visible":true"#), "{revealed}");
}

#[test]
fn abi_handle_app_event_returns_host_intents() {
    load_fixture();
    let (event_ptr, event_len) = put("onImportAnki");
    let (deck_ptr, deck_len) = put("deck");
    let imported =
        unsafe { handle_engram_app_event(event_ptr, event_len, deck_ptr, deck_len, NOW) };
    unsafe {
        dealloc(event_ptr, event_len);
        dealloc(deck_ptr, deck_len);
    }
    let imported = take(imported);

    assert!(imported.contains(r#""event":"onImportAnki""#), "{imported}");
    assert!(imported.contains(r#""hostIntent""#), "{imported}");
    assert!(
        imported.contains(r#""accept":[".apkg",".colpkg"]"#),
        "{imported}"
    );
    assert!(imported.contains(r#""type":"importAnki""#), "{imported}");
}

#[test]
fn apkg_exports_round_trip_through_wasm_abi() {
    reset_demo();
    let exported = take(export_anki_apkg());
    assert!(exported.contains(r#""ok":true"#), "{exported}");
    assert!(exported.contains(r#""apkg":""#), "{exported}");
    let bytes = apkg_bytes(&exported);

    reset();
    let ptr = alloc(bytes.len());
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len()) };
    let merged = unsafe { merge_anki_apkg(ptr, bytes.len()) };
    unsafe { dealloc(ptr, bytes.len()) };
    let merged = take(merged);
    assert!(merged.contains(r#""ok":true"#), "{merged}");
    assert!(merged.contains(r#""source":"anki-v11""#), "{merged}");
}

#[test]
fn abi_empty_inputs_return_json_errors_instead_of_trapping() {
    reset();
    let loaded = unsafe { load_snapshot(std::ptr::null(), 0) };
    let loaded = take(loaded);
    assert!(loaded.contains(r#""ok":false"#), "{loaded}");

    unsafe { dealloc(std::ptr::null_mut(), 0) };
}
