//! The path-free file picker contract: what may be selected and how it is
//! described.

mod common;
use browser_form_controls::*;
use common::*;

fn file(name: &str, media_type: Option<&str>, size: usize) -> HostFileSelection {
    HostFileSelection::new(name, name, media_type.map(str::to_string), vec![0; size])
}

/// Only the leaf name survives, without control characters; a media type is
/// lowercased, loses its parameters, and is dropped when malformed.
#[test]
fn selections_are_sanitized() {
    for (name, expected) in [
        ("C:\\Users\\a\\b.txt", "b.txt"),
        ("/home/a/b\u{7}c", "bc"),
        ("dir/", "unnamed"),
    ] {
        assert_eq!(file(name, None, 0).name, expected, "{name}");
    }
    for (authored, expected) in [
        ("Text/Plain; charset=utf-8", Some("text/plain")),
        ("image/svg+xml", Some("image/svg+xml")),
        ("text", None),
        ("/plain", None),
        ("text/", None),
        ("text/pl ain", None),
    ] {
        assert_eq!(
            file("f", Some(authored), 0).media_type.as_deref(),
            expected,
            "{authored}"
        );
    }
}

/// `accept` tokens are extensions, `category/*` ranges or media types; other
/// tokens are ignored.
#[test]
fn accept_parsing() {
    let filters = parse_accept_filters(Some(
        " .PNG , image/*, text/plain, ., .a?b, */*, /*, a b/*, nonsense, text/x y",
    ));
    assert_eq!(
        filters,
        vec![
            FileAcceptFilter::Extension(".png".into()),
            FileAcceptFilter::MediaRange("image".into()),
            FileAcceptFilter::MediaType("text/plain".into()),
        ]
    );
    assert!(parse_accept_filters(None).is_empty());
}

/// The picker request carries the normalized filters; it is refused for
/// disabled or non-file controls.
#[test]
fn picker_requests() {
    let model = model(
        "<input id=c type=file multiple accept='.PNG,Image/*,text/plain'>\
         <input id=d type=file disabled><input id=t>",
    );
    let request = model.file_picker_request(&key(&model, "c")).unwrap();
    assert_eq!(request.accept_attribute(), ".png,image/*,text/plain");
    assert_eq!(
        request.to_host_json(),
        format!(
            "{{\"key\":\"{}\",\"accept\":\".png,image/*,text/plain\",\"multiple\":true}}",
            request.key
        )
    );
    for id in ["d", "t"] {
        assert_eq!(model.file_picker_request(&key(&model, id)), None);
    }
    assert_eq!(model.file_picker_request("nope"), None);
}

/// Files matching any filter are kept, by extension, exact type or range;
/// the rest are reported once.
#[test]
fn accept_filtering() {
    let (mut model, key) =
        focused("<input id=c type=file multiple accept='.log,audio/*,text/plain'>");
    model.apply_file_selection(
        &key,
        vec![
            file("A.LOG", None, 1),
            file("s", Some("audio/ogg"), 1),
            file("t", Some("text/plain"), 1),
            file("x.bin", Some("video/mp4"), 1),
            file("y", None, 1),
        ],
    );
    let state = model.file_state(&key).unwrap();
    assert_eq!(
        state
            .files
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>(),
        ["A.LOG", "s", "t"]
    );
    assert_eq!(state.value_text, "3 files selected");
    assert_eq!(codes(&state.diagnostics), ["accept-mismatch"]);
    assert_eq!(value(&model, &key), "A.LOG, s, t");
}

/// A single-file input keeps the first acceptable file.
#[test]
fn single_selection() {
    let (mut model, key) = focused("<input id=c type=file>");
    assert_eq!(
        model.file_state(&key).unwrap().value_text,
        "No file selected"
    );
    let effect = model.apply_file_selection(&key, vec![file("a", None, 2), file("b", None, 2)]);
    assert_eq!(
        effect,
        Some(ControlEffect::FilesChanged {
            key: key.clone(),
            files: vec![ControlFileItemState {
                opaque_id: "a".into(),
                name: "a".into(),
                media_type: None,
                size: 2,
            }],
        })
    );
    assert_eq!(model.file_state(&key).unwrap().value_text, "a");
    assert_eq!(model.selected_files(&key).unwrap().len(), 1);
}

/// Count, per-file and total byte bounds are each enforced and reported.
#[test]
fn selection_bounds() {
    let (mut model, key) = focused("<input id=c type=file multiple>");
    model.apply_file_selection(&key, vec![file("f", None, 0); MAX_SELECTED_FILES + 1]);
    let state = model.file_state(&key).unwrap();
    assert_eq!(state.files.len(), MAX_SELECTED_FILES);
    assert_eq!(codes(&state.diagnostics), ["too-many-files"]);

    model.apply_file_selection(
        &key,
        vec![
            file("big", None, MAX_SELECTED_FILE_BYTES + 1),
            file("big2", None, MAX_SELECTED_FILE_BYTES + 1),
            file("full", None, MAX_SELECTED_TOTAL_BYTES),
            file("extra", None, 1),
        ],
    );
    let state = model.file_state(&key).unwrap();
    assert_eq!(state.files.len(), 1);
    assert_eq!(
        codes(&state.diagnostics),
        ["file-too-large", "selection-too-large"]
    );
}

/// File operations are refused on disabled and non-file controls.
#[test]
fn refusals() {
    let mut model = model("<input id=c type=file disabled><input id=t>");
    let [c, t] = ["c", "t"].map(|id| key(&model, id));
    assert_eq!(model.apply_file_selection(&c, Vec::new()), None);
    assert_eq!(model.apply_file_selection(&t, Vec::new()), None);
    assert_eq!(model.apply_file_selection("nope", Vec::new()), None);
    assert_eq!(model.selected_files(&t), None);
    assert_eq!(model.selected_files("nope"), None);
    assert_eq!(model.file_state(&t), None);
    assert_eq!(model.file_state("nope"), None);
}
