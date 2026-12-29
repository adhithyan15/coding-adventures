//! The `application/x-www-form-urlencoded` serializer and multipart names.

mod common;
use browser_form_controls::*;
use browser_form_submission::*;
use common::*;

/// The URL standard's byte set: ASCII alphanumerics and `*-._` pass, space
/// becomes `+`, every other UTF-8 byte is percent-encoded in upper case.
#[test]
fn urlencoded_byte_set() {
    assert_eq!(
        encode_form_entries(&entries(&[
            ("AZaz09*-._", " ~!'()"),
            ("é", "+&=%#"),
            ("", ""),
        ])),
        "AZaz09*-._=+%7E%21%27%28%29&%C3%A9=%2B%26%3D%25%23&="
    );
    assert_eq!(encode_form_entries(&[]), "");
}

/// In multipart, CR, LF and `"` in a field name are percent-escaped so that
/// a name cannot end its header early.
#[test]
fn multipart_field_names_cannot_break_the_header() {
    let (model, document) = load("<form method=post enctype=multipart/form-data></form>");
    let navigation = navigation(
        dispatch_request_submit(&document, &model, 0, None, URL, |event| {
            if let Some(data) = event.form_data_mut() {
                data.push(FormDataEntry {
                    name: "a\"\r\nb".into(),
                    value: FormDataValue::File(HostFileSelection::new("o", "f", None, Vec::new())),
                });
            }
        })
        .map(|outcome| outcome.activation),
    );
    let body = String::from_utf8(navigation.body).unwrap();
    assert!(
        body.contains("name=\"a%22%0D%0Ab\"; filename=\"f\"\r\n"),
        "{body:?}"
    );
}

/// The boundary depends only on the data, and differs when the data does.
#[test]
fn multipart_boundaries_are_repeatable() {
    let send = |value: &str| {
        submit(&format!(
            "<form method=post enctype=multipart/form-data><input name=a value={value}></form>"
        ))
        .content_type
    };
    assert_eq!(send("1"), send("1"));
    assert_ne!(send("1"), send("2"));
}
