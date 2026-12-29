//! The form submission algorithm: who submits, which attributes win, where
//! the request goes, and the errors along the way.

mod common;
use browser_form_submission::*;
use common::*;

/// `formaction`, `formmethod`, `formenctype` and `formtarget` on the
/// submitter override the form's own attributes; another button does not
/// inherit them. Keyword matching is ASCII case-insensitive.
#[test]
fn submitter_overrides_win() {
    let page = "<form action=/form method=GET target=frame>\
         <input name=q value=1>\
         <button id=plain>plain</button>\
         <button id=fancy formaction=/button formmethod=POST \
          formenctype=Multipart/Form-Data formtarget=_blank>fancy</button></form>";

    let plain = navigation(activate(page, "plain"));
    assert_eq!(plain.method, FormMethod::Get);
    assert_eq!(plain.url, "http://example.test/form?q=1");
    assert_eq!(plain.target.as_deref(), Some("frame"));
    assert_eq!(plain.content_type, None);
    assert_eq!(plain.body, Vec::<u8>::new());

    let fancy = navigation(activate(page, "fancy"));
    assert_eq!(fancy.method, FormMethod::Post);
    assert_eq!(fancy.url, "http://example.test/button");
    assert_eq!(fancy.target.as_deref(), Some("_blank"));
    assert!(fancy
        .content_type
        .unwrap()
        .starts_with("multipart/form-data; boundary="));
}

/// An absent or empty action means the document's own address, even under a
/// `<base>`; a relative one resolves against `<base>` or the document.
#[test]
fn action_resolution() {
    for (markup, expected) in [
        ("<form method=post></form>", URL),
        ("<form method=post action=''></form>", URL),
        (
            "<base href=http://other.test/root/><form method=post action=''></form>",
            URL,
        ),
        (
            "<form method=post action=next></form>",
            "http://example.test/dir/next",
        ),
        (
            "<base href=http://other.test/root/><form method=post action=next></form>",
            "http://other.test/root/next",
        ),
        (
            "<form method=post action=https://abs.test/x></form>",
            "https://abs.test/x",
        ),
    ] {
        assert_eq!(submit(markup).url, expected, "{markup}");
    }
}

/// An empty `formaction` also means the document's address, overriding the
/// form's action.
#[test]
fn an_empty_formaction_is_the_document() {
    let navigation = navigation(activate(
        "<form method=post action=/elsewhere><button id=b formaction=''>b</button></form>",
        "b",
    ));
    assert_eq!(navigation.url, URL);
}

/// GET puts the entries in the query and ignores `enctype` altogether.
#[test]
fn get_ignores_enctype() {
    let navigation = submit("<form enctype=text/plain><input name=a value=b></form>");
    assert_eq!(navigation.url, "http://example.test/dir/page?a=b");
    assert_eq!(navigation.content_type, None);
}

/// `rel` tokens on the form are carried to the host; `noreferrer` implies
/// `noopener`.
#[test]
fn rel_tokens() {
    for (rel, opener, noopener, noreferrer) in [
        ("", false, false, false),
        ("opener", true, false, false),
        ("noopener", false, true, false),
        ("noreferrer", false, true, true),
    ] {
        let page = format!("<form rel='{rel}'><button id=b>b</button></form>");
        let navigation = navigation(activate(&page, "b"));
        assert_eq!(
            (
                navigation.rel_opener,
                navigation.rel_noopener,
                navigation.rel_noreferrer
            ),
            (opener, noopener, noreferrer),
            "{rel}"
        );
    }
}

/// Methods and POST encodings this planner cannot carry out are reported,
/// not silently changed (UI54). `dialog` closes a dialog rather than
/// navigating; `text/plain` is not implemented.
#[test]
fn unsupported_method_and_encoding_are_errors() {
    assert_eq!(
        activate("<form method=dialog><button id=b>b</button></form>", "b"),
        Err(FormPlanningError::UnsupportedMethod("dialog".into()))
    );
    assert_eq!(
        activate(
            "<form method=post enctype=TEXT/PLAIN><button id=b>b</button></form>",
            "b"
        ),
        Err(FormPlanningError::UnsupportedEncoding("text/plain".into()))
    );
}

/// A target that cannot be resolved is an error, for both methods.
#[test]
fn an_unresolvable_action_is_an_error() {
    for method in ["get", "post"] {
        let (model, document) = load(&format!(
            "<form method={method} action=relative><button id=b>b</button></form>"
        ));
        assert_eq!(
            plan_activation(&document, &model, &key(&model, "b"), "not a url"),
            Err(FormPlanningError::InvalidAction("relative".into()))
        );
    }
    let (model, document) = load("<form><button id=b>b</button></form>");
    assert_eq!(
        plan_activation(&document, &model, &key(&model, "b"), "not a url"),
        Err(FormPlanningError::InvalidAction("not a url".into()))
    );
}

/// Activating something that is not a submit or reset button does nothing;
/// a key that names no control, or a control with no form owner, is an error.
#[test]
fn activation_targets() {
    let page = "<form><input id=text><button id=plain type=button>p</button></form>\
                <input id=loose><input id=lost form=nowhere>";
    for id in ["text", "plain"] {
        assert_eq!(activate(page, id), Ok(FormActivation::None));
    }
    for id in ["loose", "lost"] {
        let (model, document) = load(page);
        let key = key(&model, id);
        let missing = FormPlanningError::MissingForm(key.clone());
        assert_eq!(
            plan_activation(&document, &model, &key, URL),
            Err(missing.clone())
        );
        assert_eq!(
            plan_implicit_submission(&document, &model, &key, URL),
            Err(missing)
        );
    }
    let (model, document) = load(page);
    let unknown = Err(FormPlanningError::UnknownControl("nope".into()));
    assert_eq!(plan_activation(&document, &model, "nope", URL), unknown);
    assert_eq!(
        plan_implicit_submission(&document, &model, "nope", URL),
        unknown
    );
}

/// Implicit submission fires the form's default button, so that button's
/// entry and overrides apply; with no button the form just submits.
#[test]
fn implicit_submission() {
    let with_button = "<form id=f action=/a><input id=q name=q value=1></form>\
         <form><button name=wrong>w</button></form>\
         <button form=f name=go value=g formaction=/b>g</button>";
    let (model, document) = load(with_button);
    let sent = navigation(plan_implicit_submission(
        &document,
        &model,
        &key(&model, "q"),
        URL,
    ));
    assert_eq!(sent.url, "http://example.test/b?q=1&go=g");

    let (model, document) = load("<form action=/a><input id=q name=q value=1></form>");
    let sent = navigation(plan_implicit_submission(
        &document,
        &model,
        &key(&model, "q"),
        URL,
    ));
    assert_eq!(sent.url, "http://example.test/a?q=1");
}

/// `requestSubmit(submitter)` accepts only an enabled submit button owned by
/// that form, and the form index must exist.
#[test]
fn request_submit_checks_its_arguments() {
    let (model, document) = load(
        "<form><button id=off disabled>o</button></form>\
         <form><button id=other>o</button><button id=r type=reset>r</button></form>",
    );
    let request = |form, submitter: Option<&str>| {
        dispatch_request_submit(&document, &model, form, submitter, URL, |_| {})
    };
    for id in ["other", "r"] {
        let key = key(&model, id);
        assert_eq!(
            request(0, Some(&key)),
            Err(FormPlanningError::InvalidSubmitter(key))
        );
    }
    let off = key(&model, "off");
    assert_eq!(
        request(0, Some(&off)),
        Err(FormPlanningError::DisabledSubmitter(off.clone()))
    );
    assert_eq!(
        request(0, Some("nope")),
        Err(FormPlanningError::UnknownControl("nope".into()))
    );
    assert_eq!(
        request(9, None),
        Err(FormPlanningError::MissingForm("form:9".into()))
    );
}

/// `form.reset()` fires a cancelable `reset` and reports which form to reset;
/// the validity methods likewise need a form that exists.
#[test]
fn scripted_reset_and_missing_forms() {
    let (model, document) = load("<form></form><form id=two></form>");
    assert_eq!(
        dispatch_form_reset(&document, 1, |_| {}),
        Ok(FormDispatchOutcome {
            activation: FormActivation::Reset {
                form_id: Some("two".into()),
                form_index: 1
            },
            events: vec![FormLifecycleEvent::Reset {
                form_id: Some("two".into()),
                form_index: 1,
                cancelable: true,
                default_prevented: false
            }],
        })
    );
    let missing = FormPlanningError::MissingForm("form:2".into());
    assert_eq!(
        dispatch_form_reset(&document, 2, |_| {}),
        Err(missing.clone())
    );
    assert_eq!(
        check_form_validity(&document, &model, 2, |_| {}),
        Err(missing.clone())
    );
    assert_eq!(
        report_form_validity(&document, &model, 2, |_| {}),
        Err(missing)
    );
}

/// `preventDefault` works on cancelable events only, and `formdata` is not
/// cancelable at all. Only `formdata` exposes an entry list.
#[test]
fn event_cancellation_rules() {
    let mut fixed = FormLifecycleEvent::Submit {
        form_id: None,
        form_index: 0,
        submitter_key: None,
        cancelable: false,
        default_prevented: false,
    };
    assert!(!fixed.prevent_default());
    assert!(!fixed.default_prevented());
    assert_eq!(fixed.form_data_mut(), None);

    let mut reset = FormLifecycleEvent::Reset {
        form_id: None,
        form_index: 0,
        cancelable: false,
        default_prevented: false,
    };
    let mut invalid = FormLifecycleEvent::Invalid {
        form_id: None,
        form_index: 0,
        diagnostic: FormDiagnostic {
            code: "value-missing",
            key: None,
            message: String::new(),
        },
        mode: FormValidationMode::Check,
        cancelable: false,
        default_prevented: false,
    };
    assert!(!reset.prevent_default());
    assert!(!invalid.prevent_default());

    let mut data = FormLifecycleEvent::FormData {
        form_id: None,
        form_index: 0,
        submitter_key: None,
        entries: Vec::new(),
    };
    assert!(!data.prevent_default());
    assert!(!data.default_prevented());
    assert_eq!(data.form_data_mut(), Some(&mut Vec::new()));
}

/// Every planning error describes itself, naming what was wrong.
#[test]
fn errors_display_their_cause() {
    use FormPlanningError::*;
    for (error, message) in [
        (UnknownControl("k".into()), "unknown form control k"),
        (MissingForm("k".into()), "control k has no associated form"),
        (UnsupportedMethod("m".into()), "unsupported form method m"),
        (
            UnsupportedEncoding("e".into()),
            "unsupported form encoding e",
        ),
        (InvalidAction("a".into()), "invalid form action a"),
        (InvalidSubmitter("k".into()), "invalid form submitter k"),
        (DisabledSubmitter("k".into()), "disabled form submitter k"),
        (
            ValueUnavailable,
            "a form value is too large to be read whole",
        ),
        (
            TooManyEntries { limit: 3 },
            "form exceeds the 3-entry limit",
        ),
        (
            PayloadTooLarge { limit: 4 },
            "form payload exceeds the 4-byte limit",
        ),
    ] {
        assert_eq!(error.to_string(), message);
    }
}

/// A `<base href>` of only whitespace leaves the document as the base.
#[test]
fn a_blank_base_is_the_document() {
    let navigation = submit("<base href='  '><form method=post action=next></form>");
    assert_eq!(navigation.url, "http://example.test/dir/next");
}

/// Activating a button carries `rel=opener` to the host.
#[test]
fn activation_carries_rel_opener() {
    let sent = navigation(activate(
        "<form rel=opener><button id=b>b</button></form>",
        "b",
    ));
    assert!(sent.rel_opener);
    assert!(!sent.rel_noopener);
}

/// A form holding a value that could not be read whole is not submitted:
/// sending it would send something other than what the page holds.
#[test]
fn an_unreadable_value_blocks_submission() {
    // Each option's text holds the next one's, so the outer ones are too
    // large to copy whole.
    let source = "<form action=/save>".to_string()
        + &"<select name=s><option><object>".repeat(100)
        + "<select name=s><option>"
        + &"w".repeat(100_000)
        + &"</select></object></select>".repeat(100)
        + "<button id=b>Go</button>";
    assert_eq!(
        activate(&source, "b"),
        Err(FormPlanningError::ValueUnavailable)
    );
    // Either projection reporting the loss is enough, here only the
    // document's.
    let (_, unreadable) = load(&source);
    let (model, _) = load("<form><button id=b>Go</button></form>");
    assert_eq!(
        plan_activation(&unreadable, &model, &key(&model, "b"), URL),
        Err(FormPlanningError::ValueUnavailable)
    );
}

/// `requestSubmit(button)` uses that button's entry and overrides, and a
/// handler can cancel a scripted `reset`.
#[test]
fn request_submit_with_a_submitter_and_a_canceled_reset() {
    let (model, document) = load("<form><button id=b name=go value=1>b</button></form>");
    let outcome =
        dispatch_request_submit(&document, &model, 0, Some(&key(&model, "b")), URL, |_| {})
            .unwrap();
    assert_eq!(
        navigation(Ok(outcome.activation)).entries,
        entries(&[("go", "1")])
    );

    let outcome = dispatch_form_reset(&document, 0, |event| {
        assert!(event.prevent_default());
    })
    .unwrap();
    assert_eq!(outcome.activation, FormActivation::None);
}
