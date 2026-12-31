//! Regressions for places where planning once differed from the HTML
//! standard's form submission rules.

mod common;
use browser_form_submission::*;
use common::*;

/// "Mutate action URL": the query is *replaced* by the encoded entry list,
/// even when that list is empty. The old query goes, the `?` stays.
#[test]
fn an_empty_entry_list_still_replaces_the_action_query() {
    let navigation = submit("<form action='/search?stale=1#top'><input></form>");
    assert_eq!(navigation.url, "http://example.test/search?#top");
}

/// A hidden `_charset_` field (ASCII case-insensitive) is filled in with the
/// submission's character encoding; the same name on a visible field is not.
#[test]
fn a_hidden_charset_field_reports_the_submission_encoding() {
    let navigation = submit(
        "<form><input type=hidden name=_CharSet_ value=latin1>\
         <input name=_charset_ value=typed></form>",
    );
    assert_eq!(
        navigation.entries,
        entries(&[("_CharSet_", "UTF-8"), ("_charset_", "typed")])
    );
}

/// A named file input with no selection is still successful: it contributes
/// one empty file with an empty filename, in either POST encoding.
#[test]
fn a_file_input_with_no_selection_sends_one_empty_file() {
    let urlencoded = submit("<form method=post><input type=file name=upload></form>");
    assert_eq!(urlencoded.body, b"upload=".to_vec());

    let multipart = submit(
        "<form method=post enctype=multipart/form-data>\
         <input type=file name=upload></form>",
    );
    let boundary = multipart
        .content_type
        .as_deref()
        .and_then(|value| value.strip_prefix("multipart/form-data; boundary="))
        .unwrap()
        .to_string();
    assert_eq!(
        String::from_utf8(multipart.body).unwrap(),
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"upload\"; filename=\"\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n\r\n--{boundary}--\r\n"
        )
    );
}

/// Names and values from every source (here a script's `formdata` edit) are
/// sent with CRLF line breaks: lone CR, lone LF and CRLF all become CRLF.
#[test]
fn line_breaks_are_crlf_in_every_name_and_value() {
    let send = |method: &str| {
        let (model, document) = load(&format!("<form method=post {method}></form>"));
        navigation(
            dispatch_request_submit(&document, &model, 0, None, URL, |event| {
                if let Some(data) = event.form_data_mut() {
                    data.push(FormDataEntry {
                        name: "a\nb".into(),
                        value: FormDataValue::Text("1\r2\n3\r\n4".into()),
                    });
                }
            })
            .map(|outcome| outcome.activation),
        )
    };
    assert_eq!(send("").body, b"a%0D%0Ab=1%0D%0A2%0D%0A3%0D%0A4".to_vec());
    let multipart = String::from_utf8(send("enctype=multipart/form-data").body).unwrap();
    assert!(
        multipart.contains("name=\"a%0D%0Ab\"\r\n\r\n1\r\n2\r\n3\r\n4\r\n--"),
        "{multipart:?}"
    );
}

/// `readonly` does not apply to checkboxes, so a required, unchecked one is
/// still validated; on a text field it does apply and bars the field.
#[test]
fn readonly_bars_only_the_controls_it_applies_to() {
    let Ok(FormActivation::Invalid(diagnostics)) = activate(
        "<form><input required readonly><input type=checkbox required readonly>\
         <button id=go>go</button></form>",
        "go",
    ) else {
        panic!("the checkbox is missing");
    };
    assert_eq!(
        diagnostics,
        vec![FormDiagnostic {
            code: "value-missing",
            key: Some("control:1".into()),
            message: "required control has no value".into(),
        }]
    );
}

/// A checked but disabled radio still satisfies its group's `required`; a
/// nameless radio is judged only by its own checkedness.
#[test]
fn radio_group_requiredness_counts_disabled_and_ignores_nameless_peers() {
    let satisfied = activate(
        "<form><input type=radio name=r required><input type=radio name=r checked disabled>\
         <button id=go>go</button></form>",
        "go",
    );
    assert_eq!(navigation(satisfied).entries, entries(&[]));

    let Ok(FormActivation::Invalid(diagnostics)) = activate(
        "<form><input type=radio required><input type=radio checked>\
         <button id=go>go</button></form>",
        "go",
    ) else {
        panic!("the first nameless radio is on its own");
    };
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].key.as_deref(), Some("control:0"));
}
