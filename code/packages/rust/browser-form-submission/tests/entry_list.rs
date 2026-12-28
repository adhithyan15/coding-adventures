//! HTML "constructing the entry list": which controls are successful, what
//! each one contributes, and in what order.

mod common;
use browser_form_controls::*;
use browser_form_submission::*;
use common::*;

/// Buttons other than the submitter, unchecked checkboxes and radios,
/// disabled controls and unnamed controls contribute nothing. A checkbox or
/// radio without a `value` sends "on"; hidden inputs send their value.
#[test]
fn only_successful_controls_contribute() {
    let navigation = navigation(activate(
        "<form>\
         <input name=text value=t>\
         <input value=nameless><input name='' value=empty-name>\
         <input name=off value=x disabled>\
         <fieldset disabled><input name=fenced value=x></fieldset>\
         <input type=checkbox name=unticked><input type=checkbox name=ticked checked>\
         <input type=checkbox name=valued value=v checked>\
         <input type=radio name=pick value=a><input type=radio name=pick value=b checked>\
         <input type=radio name=bare checked>\
         <input type=hidden name=secret value=s><input type=hidden name=blank>\
         <input type=button name=plain value=x><input type=reset name=wipe value=x>\
         <button type=button name=plain2>x</button>\
         <input type=submit name=other value=x>\
         <input type=image name=unpressed>\
         <button id=go name=go>Label is not the value</button></form>",
        "go",
    ));
    assert_eq!(
        navigation.entries,
        entries(&[
            ("text", "t"),
            ("ticked", "on"),
            ("valued", "v"),
            ("pick", "b"),
            ("bare", "on"),
            ("secret", "s"),
            ("blank", ""),
            ("go", ""),
        ])
    );
}

/// Checkedness is the *live* state: clicking changes what is sent.
#[test]
fn live_checkedness_decides_success() {
    let (mut model, document) = load(
        "<form><input id=a type=checkbox name=a checked><input id=b type=checkbox name=b>\
         <button id=go>go</button></form>",
    );
    model.pointer_activate(&key(&model, "a"));
    model.pointer_activate(&key(&model, "b"));
    let navigation = navigation(plan_activation(&document, &model, &key(&model, "go"), URL));
    assert_eq!(navigation.entries, entries(&[("b", "on")]));
}

/// A select sends each selected, enabled option in tree order; with nothing
/// selected it sends nothing. An option disabled by its optgroup never goes.
#[test]
fn select_sends_selected_enabled_options() {
    let navigation = submit(
        "<form>\
         <select name=one><option>first<option value=2 selected>second</select>\
         <select name=default><option>d1<option>d2</select>\
         <select name=none multiple><option>x</select>\
         <select name=many multiple><option selected>m1<option selected disabled>m2\
         <optgroup disabled><option selected>m3</optgroup><option selected>m4</select>\
         </form>",
    );
    assert_eq!(
        navigation.entries,
        entries(&[
            ("one", "2"),
            ("default", "d1"),
            ("many", "m1"),
            ("many", "m4"),
        ])
    );
}

/// Controls that are not rendered (the `hidden` attribute) are still
/// successful; they are read from the document.
#[test]
fn unrendered_controls_are_still_successful() {
    let navigation = submit(
        "<form>\
         <input name=t value=v hidden>\
         <input type=password name=p value=pw hidden>\
         <select name=s hidden><option selected>a<option>b</select>\
         <input type=checkbox name=c checked hidden>\
         <input type=checkbox name=u hidden>\
         <input type=file name=f hidden></form>",
    );
    assert_eq!(
        navigation.entries,
        entries(&[("t", "v"), ("p", "pw"), ("s", "a"), ("c", "on"), ("f", "")])
    );
}

/// The submitter's own entry appears at its tree position, not at the end,
/// and only the button that was activated is included.
#[test]
fn the_submitter_keeps_its_tree_position() {
    let navigation = navigation(activate(
        "<form><input name=a value=1><input type=submit id=s name=s value=Send>\
         <input type=submit name=t value=Other><input name=b value=2></form>",
        "s",
    ));
    assert_eq!(
        navigation.entries,
        entries(&[("a", "1"), ("s", "Send"), ("b", "2")])
    );
}

/// The `form` attribute moves a control into another form's entry list and
/// out of its ancestor's.
#[test]
fn the_form_attribute_reassigns_ownership() {
    let page = "<form id=a><input name=own value=1><input name=away value=2 form=b></form>\
                <input name=outside value=3 form=a>\
                <form id=b><input name=mine value=4></form>\
                <button id=go form=b>go</button>";
    assert_eq!(
        navigation(activate(page, "go")).entries,
        entries(&[("away", "2"), ("mine", "4")])
    );
    assert_eq!(
        submit(page).entries,
        entries(&[("own", "1"), ("outside", "3")])
    );
}

/// An image submitter sends `name.x`/`name.y`, or bare `x`/`y` when it has no
/// name, using the pointer coordinates given to the planner.
#[test]
fn image_submitter_coordinates() {
    for (markup, expected) in [
        (
            "<form><input id=i type=image name=map></form>",
            entries(&[("map.x", "3"), ("map.y", "4")]),
        ),
        (
            "<form><input id=i type=image></form>",
            entries(&[("x", "3"), ("y", "4")]),
        ),
    ] {
        let (model, document) = load(markup);
        let outcome = plan_activation_with_image_coordinates(
            &document,
            &model,
            &key(&model, "i"),
            URL,
            ImageSubmitCoordinates::from_local_point(3.0, 4.5),
        );
        assert_eq!(navigation(outcome).entries, expected);
    }
}

/// `dirname` adds the control's directionality right after its value, for
/// text, search and textarea controls; an empty `dirname` adds nothing.
#[test]
fn dirname_follows_its_text_control() {
    let navigation = submit(
        "<form>\
         <input name=a value=x dirname=a.dir>\
         <input type=search name=s value=y dirname=s.dir dir=rtl>\
         <textarea name=t dirname=t.dir>z</textarea>\
         <input name=e value=w dirname=''>\
         <input type=email name=m value=m@example.test dirname=m.dir></form>",
    );
    assert_eq!(
        navigation.entries,
        entries(&[
            ("a", "x"),
            ("a.dir", "ltr"),
            ("s", "y"),
            ("s.dir", "rtl"),
            ("t", "z"),
            ("t.dir", "ltr"),
            ("e", "w"),
            ("m", "m@example.test"),
        ])
    );
}

/// Selected files become one entry each. In a URL-encoded submission the
/// entry's value is the file's leaf name; in multipart the bytes go too.
#[test]
fn selected_files_in_both_post_encodings() {
    let selections = || {
        vec![
            HostFileSelection::new("1", "a\"b.bin", None, vec![1, 2]),
            HostFileSelection::new("2", "c.txt", Some("text/plain".into()), b"hi".to_vec()),
        ]
    };
    let send = |enctype: &str| {
        let (mut model, document) = load(&format!(
            "<form method=post {enctype}><input id=f type=file name=up multiple></form>"
        ));
        model.apply_file_selection(&key(&model, "f"), selections());
        navigation(
            dispatch_request_submit(&document, &model, 0, None, URL, |_| {})
                .map(|outcome| outcome.activation),
        )
    };
    let urlencoded = send("");
    assert_eq!(urlencoded.body, b"up=a%22b.bin&up=c.txt".to_vec());
    assert_eq!(
        urlencoded.files,
        selections()
            .into_iter()
            .map(|file| FormFileEntry {
                name: "up".into(),
                file
            })
            .collect::<Vec<_>>()
    );

    let multipart = send("enctype=multipart/form-data");
    let boundary = multipart
        .content_type
        .unwrap()
        .replace("multipart/form-data; boundary=", "");
    let mut expected = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"up\"; filename=\"a%22b.bin\"\r\n\
         Content-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    expected.extend([1, 2]);
    expected.extend(
        format!(
            "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"up\"; filename=\"c.txt\"\r\n\
             Content-Type: text/plain\r\n\r\nhi\r\n--{boundary}--\r\n"
        )
        .into_bytes(),
    );
    assert_eq!(multipart.body, expected);
}

/// Form-associated custom elements contribute their submission value at
/// their tree position: a string, a file, or a whole entry list. Disabled or
/// valueless elements contribute nothing.
#[test]
fn custom_element_values() {
    let (mut model, document) = load(
        "<form method=post enctype=multipart/form-data>\
         <x-a name=s></x-a><x-b name=f></x-b><x-c></x-c><x-d name=none></x-d>\
         <input name=last value=z></form>",
    );
    let keys: Vec<String> = model
        .form_associated_custom_elements()
        .iter()
        .map(|element| element.key.clone())
        .collect();
    for element in &keys {
        model
            .attach_form_associated_custom_element(element)
            .unwrap();
    }
    let file = HostFileSelection::new("o", "p.bin", None, vec![7]);
    for (element, value) in [
        (0, CustomElementFormValue::Text("one".into())),
        (1, CustomElementFormValue::File(file.clone())),
        (
            2,
            CustomElementFormValue::Entries(vec![CustomElementFormEntry {
                name: "inner".into(),
                value: CustomElementFormEntryValue::File(file.clone()),
            }]),
        ),
    ] {
        model
            .set_custom_element_form_value(&keys[element], Some(value), None)
            .unwrap();
    }
    let outcome = dispatch_request_submit(&document, &model, 0, None, URL, |_| {}).unwrap();
    let navigation = navigation(Ok(outcome.activation));
    assert_eq!(
        navigation.entries,
        entries(&[
            ("s", "one"),
            ("f", "p.bin"),
            ("inner", "p.bin"),
            ("last", "z")
        ])
    );
    assert_eq!(
        navigation.files,
        vec![
            FormFileEntry {
                name: "f".into(),
                file: file.clone()
            },
            FormFileEntry {
                name: "inner".into(),
                file
            },
        ]
    );
}

/// The planner refuses, rather than truncates, an entry list over its bound,
/// whether the page or a `formdata` handler made it that long.
#[test]
fn the_entry_count_is_bounded() {
    let too_many = Err(FormPlanningError::TooManyEntries {
        limit: MAX_FORM_ENTRIES,
    });
    let (model, document) = load(&format!(
        "<form>{}</form>",
        "<input type=hidden name=h>".repeat(MAX_FORM_ENTRIES + 1)
    ));
    assert_eq!(
        dispatch_request_submit(&document, &model, 0, None, URL, |_| {}),
        too_many
    );

    let (model, document) = load("<form></form>");
    let outcome = dispatch_request_submit(&document, &model, 0, None, URL, |event| {
        if let Some(data) = event.form_data_mut() {
            data.resize(
                MAX_FORM_ENTRIES + 1,
                FormDataEntry {
                    name: "n".into(),
                    value: FormDataValue::Text(String::new()),
                },
            );
        }
    });
    assert_eq!(outcome, too_many);
}

/// Encoded payloads are bounded in both encodings, wherever the excess is:
/// a value, a name, or a file name.
#[test]
fn the_payload_size_is_bounded() {
    let send = |form: &str, entry: FormDataEntry| {
        let (model, document) = load(form);
        dispatch_request_submit(&document, &model, 0, None, URL, |event| {
            if let Some(data) = event.form_data_mut() {
                data.push(entry.clone());
            }
        })
    };
    let text = |name: String, value: String| FormDataEntry {
        name,
        value: FormDataValue::Text(value),
    };
    let long = |length| "x".repeat(length);
    for form in ["<form></form>", "<form method=post></form>"] {
        assert_eq!(
            send(form, text("n".into(), long(MAX_ENCODED_BYTES))),
            Err(FormPlanningError::PayloadTooLarge {
                limit: MAX_ENCODED_BYTES
            })
        );
    }
    let multipart = "<form method=post enctype=multipart/form-data></form>";
    for entry in [
        text("n".into(), long(MAX_MULTIPART_BYTES)),
        text(long(MAX_MULTIPART_BYTES), String::new()),
        FormDataEntry {
            name: "f".into(),
            value: FormDataValue::File(HostFileSelection::new(
                "o",
                long(MAX_MULTIPART_BYTES),
                None,
                Vec::new(),
            )),
        },
    ] {
        assert_eq!(
            send(multipart, entry),
            Err(FormPlanningError::PayloadTooLarge {
                limit: MAX_MULTIPART_BYTES
            })
        );
    }
}
