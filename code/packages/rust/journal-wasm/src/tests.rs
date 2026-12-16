use super::*;
use serde_json::{json, Value};

fn v(s: String) -> Value {
    serde_json::from_str(&s).unwrap()
}

fn fresh() {
    reset();
    let r = v(init_json(
        r#"{"journalId":"p","name":"Personal","nowMs":1}"#,
    ));
    assert_eq!(r, json!({ "ok": true }));
}

fn cmd(c: Value) -> Value {
    v(apply_json(&json!({ "command": c, "nowMs": 5 }).to_string()))
}

fn create(id: &str, date: &str, title: &str, body: &str) -> Value {
    cmd(json!({ "type": "createEntry", "id": id, "journal": "p",
                "date": date, "title": title, "body": body }))
}

#[test]
fn everything_before_init_is_an_uninitialised_envelope() {
    reset();
    for out in [
        journals_json(),
        timeline_json(""),
        entry_json(r#"{"id":"x"}"#),
        apply_json(r#"{"command":{"type":"deleteEntry","id":"x"}}"#),
        import_json(r#"{"journal":"p","entries":[]}"#),
    ] {
        assert_eq!(v(out)["code"], "uninitialised");
    }
    assert_eq!(snapshot_json(), "null");
}

#[test]
fn init_refuses_what_create_journal_would() {
    reset();
    let r = v(init_json(r#"{"journalId":"bad id","name":"P"}"#));
    assert_eq!(r["code"], "invalidId");
    let r = v(init_json(r#"{"journalId":"p","name":"   "}"#));
    assert_eq!(r["code"], "emptyJournalName");
    assert_eq!(v(init_json("{not json")).get("code").unwrap(), "parse");
}

#[test]
fn commands_and_queries_round_trip_through_json() {
    fresh();
    assert_eq!(
        create("e1", "2025-09-23", "Lighthouse", "a walk")["ok"],
        true
    );
    assert_eq!(create("e2", "2026-09-23", "Today", "rain")["ok"], true);
    assert_eq!(
        cmd(json!({ "type": "setTags", "id": "e1", "tags": ["Travel"] }))["ok"],
        true
    );

    let t = v(timeline_json(""));
    assert_eq!(t["data"][0]["date"], "2026-09-23");
    assert_eq!(t["data"][1]["entries"], json!(["e1"]));

    let otd = v(on_this_day_json(r#"{"today":"2026-09-23"}"#));
    assert_eq!(otd["data"][0]["yearsAgo"], 1);

    let hits = v(search_json(r#"{"query":"LIGHTHOUSE"}"#));
    assert_eq!(hits["data"][0]["entry"], "e1");
    assert_eq!(hits["data"][0]["score"], 3);

    let tags = v(tag_counts_json(r#"{"journal":"p"}"#));
    assert_eq!(tags["data"], json!([{ "tag": "Travel", "count": 1 }]));

    let month = v(month_activity_json(r#"{"year":2026,"month":9}"#));
    assert_eq!(month["data"], json!([{ "day": 23, "count": 1 }]));

    let e = v(entry_json(r#"{"id":"e1"}"#));
    assert_eq!(e["data"]["title"], "Lighthouse");
    assert_eq!(e["data"]["updatedAtMs"], 5);
}

#[test]
fn rejections_carry_stable_codes() {
    fresh();
    create("e1", "2026-01-01", "", "");
    assert_eq!(create("e1", "2026-01-01", "", "")["code"], "duplicateId");
    assert_eq!(
        cmd(json!({ "type": "deleteJournal", "id": "p" }))["code"],
        "lastJournal"
    );
    assert_eq!(v(entry_json(r#"{"id":"nope"}"#))["code"], "entryNotFound");
    assert_eq!(
        cmd(json!({ "type": "setTags", "id": "e1", "tags": ["a\nb"] }))["code"],
        "invalidTag"
    );
    assert_eq!(cmd(json!({ "type": "noSuchCommand" }))["code"], "parse");
    // A bad date inside a command is a parse failure, not a panic.
    assert_eq!(create("e2", "2026-02-30", "", "")["code"], "parse");
}

#[test]
fn every_op_error_has_a_distinct_code() {
    use journal_core::TagError;
    let all = [
        OpError::JournalNotFound(JournalId::from("a")),
        OpError::EntryNotFound(EntryId::from("a")),
        OpError::DuplicateId("a".into()),
        OpError::InvalidId,
        OpError::TooManyJournals,
        OpError::IdMismatch("a".into()),
        OpError::DuplicateJournalName("a".into()),
        OpError::EmptyJournalName,
        OpError::InvalidJournalName,
        OpError::TitleTooLong,
        OpError::BodyTooLarge,
        OpError::InvalidTag {
            index: 0,
            reason: TagError::Empty,
        },
        OpError::LastJournal,
        OpError::MoveTargetIsDeleted,
    ];
    let mut codes: Vec<&str> = all.iter().map(op_code).collect();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), all.len());
}

#[test]
fn snapshot_then_load_restores_the_state() {
    fresh();
    create("e1", "2026-01-01", "Kept", "");
    let snap = snapshot_json();
    reset();
    assert_eq!(v(load_json(&snap)), json!({ "ok": true }));
    assert_eq!(v(entry_json(r#"{"id":"e1"}"#))["data"]["title"], "Kept");
}

#[test]
fn load_refuses_invalid_state_and_keeps_the_old_one() {
    fresh();
    create("keep", "2026-01-01", "", "");
    // Well-formed JSON whose entry points at a journal that does not exist.
    let hostile = json!({
        "journals": { "p": { "id": "p", "name": "P", "createdAtMs": 0 } },
        "entries": { "e": { "id": "e", "journal": "ghost", "title": "", "body": "",
                            "date": "2020-01-01", "createdAtMs": 0, "updatedAtMs": 0 } }
    });
    assert_eq!(
        v(load_json(&hostile.to_string()))["code"],
        "journalNotFound"
    );
    assert_eq!(v(load_json("[1,2"))["code"], "parse");
    // The old state survived both refusals.
    assert_eq!(v(entry_json(r#"{"id":"keep"}"#))["ok"], true);
}

#[test]
fn journals_list_alphabetically() {
    fresh();
    cmd(json!({ "type": "createJournal", "id": "w", "name": "work" }));
    cmd(json!({ "type": "createJournal", "id": "a", "name": "Art" }));
    let names: Vec<String> = v(journals_json())["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| j["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, ["Art", "Personal", "work"]);
}

#[test]
fn legacy_import_skips_and_reports_bad_rows() {
    fresh();
    create("taken", "2026-01-01", "", "");
    let args = json!({ "journal": "p", "entries": [
        { "id": "a", "title": "Old", "content": "# Hi", "createdAt": "2024-05-01", "updatedAt": 99 },
        { "id": "b", "content": "no title", "createdAt": "2024-02-30", "updatedAt": 1 },
        { "id": "taken", "createdAt": "2024-05-02", "updatedAt": 1 },
        { "id": "bad id", "createdAt": "2024-05-03", "updatedAt": 1 },
        { "id": "c", "createdAt": "2024-05-04" }
    ]});
    let r = v(import_json(&args.to_string()));
    assert_eq!(r["data"]["imported"], 2);
    assert_eq!(
        r["data"]["skipped"],
        json!([
            { "index": 1, "code": "invalidDate" },
            { "index": 2, "code": "duplicateId" },
            { "index": 3, "code": "invalidId" }
        ])
    );
    let a = v(entry_json(r#"{"id":"a"}"#))["data"].clone();
    assert_eq!(a["date"], "2024-05-01");
    assert_eq!(a["body"], "# Hi");
    assert_eq!(a["createdAtMs"], 99);
    assert_eq!(a["updatedAtMs"], 99);

    assert_eq!(
        v(import_json(r#"{"journal":"ghost","entries":[]}"#))["code"],
        "journalNotFound"
    );
    // A row that is not shaped like an entry fails the whole file.
    assert_eq!(
        v(import_json(
            r#"{"journal":"p","entries":[{"title":"no id"}]}"#
        ))["code"],
        "parse"
    );
}

#[test]
fn errors_never_echo_unchecked_input() {
    fresh();
    let evil = "x\n\u{1b}[31mFAKE\u{202e}";
    let r = v(entry_json(&json!({ "id": evil }).to_string()));
    assert_eq!(r["code"], "invalidId");
    let r = v(import_json(
        &json!({ "journal": evil, "entries": [] }).to_string(),
    ));
    assert_eq!(r["code"], "invalidId");

    // A parse error reports a position, not the offending text.
    let huge = "d".repeat(100_000);
    let snap = json!({ "journals": {}, "entries": { "e": { "date": huge } } }).to_string();
    let r = v(load_json(&snap));
    assert_eq!(r["code"], "parse");
    assert!(r["error"].as_str().unwrap().len() < 100, "{r}");
    let r = cmd(json!({ "type": "a\n\u{1b}[31mb" }));
    let msg = r["error"].as_str().unwrap();
    assert!(!msg.contains('\n') && !msg.contains('\u{1b}'), "{msg}");
}

#[test]
fn linear_memory_round_trip() {
    fresh();
    let arg = br#"{"query":"x"}"#;
    let p = alloc(arg.len());
    assert!(!p.is_null());
    unsafe {
        std::ptr::copy_nonoverlapping(arg.as_ptr(), p, arg.len());
        let out = search_export(p, arg.len());
        dealloc(p, arg.len());
        let len = u32::from_le_bytes([*out, *out.add(1), *out.add(2), *out.add(3)]) as usize;
        let body = std::str::from_utf8(std::slice::from_raw_parts(out.add(4), len)).unwrap();
        assert_eq!(v(body.to_string()), json!({ "ok": true, "data": [] }));
        dealloc(out, 4 + len);
    }
    assert!(alloc(0).is_null());
    unsafe {
        dealloc(std::ptr::null_mut(), 0);
        // Null input reads as the empty argument `{}`.
        let out = timeline_export(std::ptr::null(), 0);
        let len = u32::from_le_bytes([*out, *out.add(1), *out.add(2), *out.add(3)]) as usize;
        dealloc(out, 4 + len);
    }
}
