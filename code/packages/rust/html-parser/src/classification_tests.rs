//! # What wins when several behaviours are present
//!
//! The browser projections give each element one "kind" from the handlers and
//! flags it has. Each function is a ladder: the first rung that holds names the
//! element. These tests climb every ladder twice: each signal on its own, and
//! each signal together with everything below it.

use super::*;

/// Check a ladder of `labels.len()` signals. `kind` is given which signals are
/// present.
fn ladder(labels: &[&str], fallback: &str, kind: impl Fn(&[bool]) -> String) {
    let count = labels.len();
    assert_eq!(kind(&vec![false; count]), fallback, "nothing present");
    for (rung, label) in labels.iter().enumerate() {
        let alone: Vec<bool> = (0..count).map(|index| index == rung).collect();
        assert_eq!(kind(&alone), *label, "signal {rung} alone");
        let and_below: Vec<bool> = (0..count).map(|index| index >= rung).collect();
        assert_eq!(kind(&and_below), *label, "signal {rung} and those below");
    }
}

/// A handler list that is present or empty.
fn on(present: bool) -> Vec<String> {
    if present {
        vec!["onpointerdown".to_string()]
    } else {
        Vec::new()
    }
}

#[test]
fn script_behaviour_ladders() {
    ladder(
        &[
            "service-worker-registration",
            "shared-worker",
            "dedicated-worker",
            "dedicated-worker",
            "channel-messaging",
            "channel-messaging",
            "post-message",
            "post-message",
        ],
        "worker-messaging-metadata",
        |s| {
            browser_script_worker_messaging_kind(
                s[2], s[1], s[0], s[6], s[7], s[4], s[5], s[3], false,
            )
        },
    );
    let module_worker = browser_script_worker_messaging_kind(
        true, false, false, false, false, false, false, false, true,
    );
    assert_eq!(module_worker, "module-worker");
    // A module hint without a worker is not one.
    let hint_alone = browser_script_worker_messaging_kind(
        false, false, false, false, false, false, false, false, true,
    );
    assert_eq!(hint_alone, "worker-messaging-metadata");

    ladder(
        &[
            "worker-cache-storage",
            "worker-cache-storage",
            "database-storage",
            "storage-manager",
            "client-key-value-storage",
            "client-key-value-storage",
            "client-key-value-storage",
            "storage-event-listener",
        ],
        "storage-metadata",
        |s| browser_script_storage_access_kind(s[4], s[5], s[6], s[2], s[1], s[0], s[3], s[7]),
    );
}

#[test]
fn page_lifecycle_and_animation_ladders() {
    ladder(
        &["unload", "load", "visibility", "history", "network"],
        "lifecycle",
        |s| browser_lifecycle_kind(&on(s[1]), &on(s[0]), &on(s[2]), &on(s[3]), &on(s[4]), &[]),
    );
    let none = Vec::new();
    assert_eq!(
        browser_lifecycle_kind(&none, &none, &none, &none, &none, &on(true)),
        "error-recovery"
    );
    for other in 0..5 {
        let list = |index| on(index == other);
        let kind =
            browser_lifecycle_kind(&list(0), &list(1), &list(2), &list(3), &list(4), &on(true));
        assert_eq!(kind, "lifecycle-error", "with signal {other}");
    }

    let animation = |s: &[bool; 10]| {
        browser_animation_interaction_kind(
            &on(s[0]),
            &on(s[1]),
            &on(s[2]),
            &on(s[3]),
            &on(s[4]),
            &on(s[5]),
            &on(s[6]),
            &on(s[7]),
            &on(s[8]),
            &on(s[9]),
        )
    };
    let only = |index: usize| {
        let mut signals = [false; 10];
        signals[index] = true;
        animation(&signals)
    };
    for (index, label) in [
        "animation",
        "animation-start",
        "animation-iteration",
        "animation-end",
        "animation-cancel",
        "transition",
        "transition-run",
        "transition-start",
        "transition-end",
        "animation-cancel",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(only(index), *label, "signal {index}");
    }
    let mut both = [false; 10];
    both[0] = true;
    both[5] = true;
    assert_eq!(animation(&both), "animation-transition");
}

#[test]
fn pointer_drag_and_scroll_ladders() {
    let drag = |source, target, handlers, pointers, blocked| {
        browser_drag_kind(source, target, &on(handlers), &on(pointers), &on(blocked))
    };
    assert_eq!(drag(true, true, true, true, true), "blocked");
    assert_eq!(
        drag(true, true, true, true, false),
        "drag-source-and-drop-target"
    );
    assert_eq!(drag(true, false, true, true, false), "drag-source");
    assert_eq!(drag(false, true, true, true, false), "drop-target");
    assert_eq!(drag(false, false, true, true, false), "drag-handler");
    assert_eq!(drag(false, false, false, true, false), "pointer-handler");
    assert_eq!(drag(false, false, false, false, false), "metadata");

    ladder(
        &[
            "blocked",
            "drag-source",
            "drop-target",
            "wheel-target",
            "touch-target",
            "pointer-target",
            "mouse-target",
            "click-target",
            "command-target",
            "editing-target",
        ],
        "metadata",
        |s| {
            browser_pointer_kind(
                None,
                s[8],
                s[9],
                &on(s[5]),
                &on(s[6]),
                &on(s[4]),
                &on(s[3]),
                &on(s[7]),
                &on(s[1]),
                &on(s[2]),
                &on(s[0]),
            )
        },
    );
    let none = Vec::new();
    let pointer = |draggable, drop: &[String]| {
        browser_pointer_kind(
            draggable, false, false, &none, &none, &none, &none, &none, &none, drop, &none,
        )
    };
    assert_eq!(
        pointer(Some("true"), &on(true)),
        "drag-source-and-drop-target"
    );
    assert_eq!(pointer(Some("true"), &none), "drag-source");

    let scroll = |source: &str, s: &[bool]| {
        let role = s[1].then_some("scrollbar");
        browser_scroll_kind(source, role, &on(s[2]), &on(s[3]), &on(s[4]), &on(s[0]))
    };
    let labels = [
        "blocked",
        "scrollbar",
        "scroll-handler",
        "wheel-target",
        "touch-scroll-target",
    ];
    ladder(&labels, "metadata", |s| scroll("element", s));
    assert_eq!(scroll("document", &[false; 5]), "document-scroll");
    assert_eq!(scroll("body", &[false; 5]), "body-scroll");
}

#[test]
fn text_control_ladders() {
    ladder(
        &[
            "blocked",
            "paste-target",
            "cut-target",
            "copy-source",
            "input-editor",
            "editing-host",
            "readonly-text",
            "multiline-text",
        ],
        "text-control",
        |s| {
            browser_clipboard_kind(
                s[6],
                s[7],
                s[5],
                &on(s[3]),
                &on(s[2]),
                &on(s[1]),
                &on(s[4]),
                &on(s[0]),
            )
        },
    );
    ladder(
        &[
            "blocked",
            "selection-change",
            "select-handler",
            "editing-host",
            "readonly-text",
            "multiline-text",
            "input-selection",
        ],
        "text-control",
        |s| browser_selection_kind(s[4], s[5], s[3], &on(s[2]), &on(s[1]), &on(s[6]), &on(s[0])),
    );
    let event = |present: bool, name: &str| present.then(|| name.to_string());
    ladder(
        &[
            "blocked",
            "ime-session",
            "ime-update",
            "ime-commit",
            "beforeinput-target",
            "editing-host",
            "readonly-text",
            "multiline-text",
            "input-target",
        ],
        "text-control",
        |s| {
            let composition: Vec<String> = [
                event(s[1], "oncompositionstart"),
                event(s[2], "oncompositionupdate"),
                event(s[3], "oncompositionend"),
            ]
            .into_iter()
            .flatten()
            .collect();
            browser_composition_kind(
                s[6],
                s[7],
                s[5],
                &composition,
                &on(s[4]),
                &on(s[8]),
                &on(s[0]),
            )
        },
    );
}

#[test]
fn a_url_is_absolute_only_with_a_well_formed_scheme() {
    for url in ["http://a", "mailto:x", "a+b-c.1:x"] {
        assert!(is_absolute_url(url), "{url}");
    }
    for url in [
        "", "relative", ":x", "1a:x", "a b:x", "/a:b", "?a:b", "#a:b",
    ] {
        assert!(!is_absolute_url(url), "{url}");
    }
}

/// Each way a `<link>` resource can be incomplete is reported by name.
#[test]
fn incomplete_link_resources_say_what_is_missing() {
    let reasons = |markup: &str| -> Vec<String> {
        let page = format!("<head>{markup}</head>");
        let document = parse_browser_document(&page).expect("parses");
        document
            .resources
            .iter()
            .flat_map(browser_link_resource_block_reasons)
            .collect()
    };
    for (markup, reason) in [
        ("<link rel=preload href=https://a/x>", "preload-missing-as"),
        (
            "<link rel=preload as=image imagesrcset='x 1x' href=https://a/x>",
            "responsive-image-preload-missing-sizes",
        ),
        (
            "<link rel=preload as=image imagesizes=1px href=https://a/x>",
            "responsive-image-preload-missing-srcset",
        ),
        (
            "<link rel=mask-icon href=https://a/x>",
            "mask-icon-missing-color",
        ),
        (
            "<link rel=icon href=https://a/x>",
            "icon-missing-size-or-type",
        ),
        (
            "<link rel=alternate href=https://a/x>",
            "alternate-missing-descriptor",
        ),
        ("<link rel=stylesheet href=x.css>", "unresolved-url"),
    ] {
        assert!(
            reasons(markup).iter().any(|found| found == reason),
            "{markup}: {:?}",
            reasons(markup)
        );
    }
    for complete in [
        "<link rel=preload as=image imagesrcset='x 1x' imagesizes=1px href=https://a/x>",
        "<link rel=preload as=script href=https://a/x>",
        "<link rel=mask-icon color=red href=https://a/x>",
        "<link rel=icon sizes=16x16 href=https://a/x>",
        "<link rel=icon type=image/png href=https://a/x>",
        "<link rel=alternate title=t href=https://a/x>",
        "<link rel=alternate hreflang=fr href=https://a/x>",
        "<link rel=alternate type=text/xml href=https://a/x>",
    ] {
        assert_eq!(reasons(complete), Vec::<String>::new(), "{complete}");
    }
}
