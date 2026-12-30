//! Text editing: keys, caret movement, selection, clipboard, composition,
//! undo history, and which controls refuse to be edited.

mod common;
use browser_form_controls::*;
use common::*;

const TEXT: &str = "<input id=c value='ab cd'>";

/// Arrow keys move one character, Home/End to the line ends; with Shift the
/// anchor stays. A plain arrow first collapses a selection to its near edge.
#[test]
fn caret_keys() {
    let (mut model, key) = focused(TEXT);
    let mut press =
        |name, shift| model.key_down_with_shift(ControlKey::from_name(name).unwrap(), shift);
    assert_eq!(press("arrow-left", false), selected(&key, 4, 4));
    assert_eq!(press("arrow-right", false), selected(&key, 5, 5));
    assert_eq!(press("home", false), selected(&key, 0, 0));
    assert_eq!(press("end", false), selected(&key, 5, 5));
    assert_eq!(press("arrow-left", true), selected(&key, 5, 4));
    assert_eq!(press("arrow-left", false), selected(&key, 4, 4));
    assert_eq!(press("arrow-left", true), selected(&key, 4, 3));
    assert_eq!(press("arrow-right", false), selected(&key, 4, 4));
    assert_eq!(press("arrow-left", true), selected(&key, 4, 3));
    assert_eq!(press("arrow-right", true), selected(&key, 4, 4));
    assert_eq!(press("home", true), selected(&key, 4, 0));
    assert_eq!(press("word-right", false), selected(&key, 4, 4));
    assert_eq!(press("word-left", false), selected(&key, 3, 3));
    assert_eq!(press("word-left", true), selected(&key, 3, 0));
    assert_eq!(press("escape", false), None);
    assert_eq!(press("tab", false), None);
}

/// Accessibility movement by each unit, forwards, backwards and extending;
/// without extending, an existing selection collapses to the edge moved to.
#[test]
fn movement_by_unit() {
    let (mut model, key) = focused("<textarea id=c>ab cd\nef</textarea>");
    let mut go = |forward, unit, extend| {
        model.accessibility_action(ControlAccessibilityAction::Move {
            forward,
            unit,
            extend,
        })
    };
    use ControlNavigationUnit::*;
    assert_eq!(go(false, Document, false), selected(&key, 0, 0));
    assert_eq!(go(true, Grapheme, false), selected(&key, 1, 1));
    assert_eq!(go(false, Grapheme, false), selected(&key, 0, 0));
    assert_eq!(go(true, Word, false), selected(&key, 3, 3));
    assert_eq!(go(true, Line, false), selected(&key, 5, 5));
    assert_eq!(go(false, Line, false), selected(&key, 0, 0));
    assert_eq!(go(true, Document, true), selected(&key, 0, 8));
    assert_eq!(go(false, Word, false), selected(&key, 0, 0));
    assert_eq!(go(true, Word, true), selected(&key, 0, 3));
    assert_eq!(go(true, Word, false), selected(&key, 3, 3));
    assert_eq!(go(true, Grapheme, true), selected(&key, 3, 4));
}

/// Backspace and Delete remove one grapheme or the selection, and do nothing
/// at the ends of the value.
#[test]
fn deletion() {
    let (mut model, key) = focused("<input id=c value=abc>");
    assert_eq!(model.key_down(ControlKey::Delete), None);
    assert_eq!(model.key_down(ControlKey::Backspace), changed(&key, "ab"));
    model.key_down(ControlKey::Home);
    assert_eq!(model.key_down(ControlKey::Backspace), None);
    assert_eq!(model.key_down(ControlKey::Delete), changed(&key, "b"));
    assert_eq!(model.key_down(ControlKey::SelectAll), selected(&key, 0, 1));
    assert_eq!(model.key_down(ControlKey::Delete), changed(&key, ""));
    assert_eq!(model.key_down(ControlKey::Backspace), None);
}

/// Space types a space in a text field and Enter a newline in a textarea;
/// Enter in a single-line field activates nothing.
#[test]
fn space_and_enter() {
    let (mut model, key) = focused("<textarea id=c>a</textarea>");
    assert_eq!(model.key_down(ControlKey::Space), changed(&key, "a "));
    assert_eq!(model.key_down(ControlKey::Enter), changed(&key, "a \n"));

    let (mut model, _) = focused("<input id=c>");
    assert_eq!(model.key_down(ControlKey::Enter), None);
    assert_eq!(model.key_down(ControlKey::ArrowUp), None);
    assert_eq!(model.key_down(ControlKey::ArrowDown), None);
}

/// Read-only and disabled fields refuse every mutation but still allow the
/// caret to move and text to be copied.
#[test]
fn read_only_fields_cannot_be_changed() {
    let (mut model, key) = focused("<input id=c value=ab readonly>");
    assert_eq!(model.text_input("x"), None);
    assert_eq!(model.key_down(ControlKey::Backspace), None);
    assert_eq!(model.key_down(ControlKey::Undo), None);
    assert_eq!(model.key_down(ControlKey::Redo), None);
    assert_eq!(model.update_composition("x"), None);
    assert_eq!(
        model.accessibility_action(ControlAccessibilityAction::SetValue("z".into())),
        None
    );
    assert_eq!(model.key_down(ControlKey::SelectAll), selected(&key, 0, 2));
    assert_eq!(model.copy_selection().as_deref(), Some("ab"));
    assert_eq!(model.cut_selection(), None);
    assert_eq!(value(&model, &key), "ab");
}

/// With nothing focused, editing requests are ignored.
#[test]
fn nothing_happens_without_focus() {
    let mut model = model(TEXT);
    assert_eq!(model.focused_key(), None);
    assert_eq!(model.focused(), None);
    assert_eq!(model.text_input("x"), None);
    assert_eq!(model.key_down(ControlKey::Home), None);
    assert_eq!(model.update_composition("x"), None);
    assert_eq!(model.commit_composition(), None);
    assert_eq!(model.cancel_composition(), None);
    assert_eq!(model.undo(), None);
    assert_eq!(model.copy_selection(), None);
    assert_eq!(model.paste_text("x"), None);
    assert!(!model.advance_caret_blink(600));
    assert_eq!(
        model.pointer_drag(0.0, 0.0, ControlTextMetrics::default()),
        None
    );
    assert_eq!(
        model.pointer_drag_autoscroll(0.0, 0.0, 1.0, 1.0, ControlTextMetrics::default()),
        None
    );
    for action in [
        ControlAccessibilityAction::Activate,
        ControlAccessibilityAction::SetSelection(ControlSelection::collapsed(0)),
        ControlAccessibilityAction::SetValue("x".into()),
        ControlAccessibilityAction::Increment,
        ControlAccessibilityAction::SetIndeterminate(true),
        ControlAccessibilityAction::SelectOption {
            index: 0,
            extend: false,
            toggle: false,
        },
        ControlAccessibilityAction::ShowSuggestions(String::new()),
        ControlAccessibilityAction::MoveSuggestion { forward: true },
        ControlAccessibilityAction::CommitSuggestion,
        ControlAccessibilityAction::DismissSuggestions,
        ControlAccessibilityAction::Redo,
    ] {
        assert_eq!(model.accessibility_action(action), None);
    }
}

/// Empty input changes nothing, and neither does pasting nothing over an
/// empty selection.
#[test]
fn empty_edits_are_ignored() {
    let (mut model, _) = focused(TEXT);
    assert_eq!(model.text_input(""), None);
    assert_eq!(model.paste_text(""), None);
}

/// `maxlength` stops typing at the limit; a replacement that cannot fit at
/// all, with nothing selected, changes nothing.
#[test]
fn maxlength_limits_typing() {
    let (mut model, key) = focused("<input id=c value=ab maxlength=3>");
    assert_eq!(model.text_input("cde"), changed(&key, "abc"));
    assert_eq!(model.text_input("f"), None);
    model.key_down(ControlKey::SelectAll);
    assert_eq!(model.text_input("wxyz"), changed(&key, "wxy"));
}

/// Selection offsets are clamped to the value; controls without selectable
/// text have no selection to set.
#[test]
fn set_selection_is_clamped() {
    let mut model = model("<input id=c value=ab><input id=n type=number value=1>");
    let (text, number) = (key(&model, "c"), key(&model, "n"));
    assert_eq!(model.set_selection(&text, 9, 1), selected(&text, 2, 1));
    assert_eq!(model.set_selection(&number, 0, 1), None);
    assert_eq!(model.set_selection("nope", 0, 1), None);
}

/// Undo and redo walk the edit history; a new edit discards the redo side,
/// and the history keeps only the latest hundred steps.
#[test]
fn history() {
    let (mut model, key) = focused("<input id=c>");
    assert_eq!(model.undo(), None);
    assert_eq!(model.redo(), None);
    model.text_input("a");
    assert_eq!(model.undo(), changed(&key, ""));
    assert_eq!(model.redo(), changed(&key, "a"));
    assert_eq!(model.key_down(ControlKey::Undo), changed(&key, ""));
    model.text_input("b");
    assert_eq!(model.key_down(ControlKey::Redo), None);
    for _ in 0..100 {
        model.text_input("x");
    }
    let mut steps = 0;
    while model.undo().is_some() {
        steps += 1;
    }
    assert_eq!(steps, 100);
    assert_eq!(value(&model, &key), "b");
}

/// An IME composition is held apart from the value until committed, and
/// cancelling drops it.
#[test]
fn composition() {
    let (mut model, key) = focused("<input id=c value=a>");
    assert_eq!(model.commit_composition(), None);
    assert_eq!(model.cancel_composition(), None);
    assert_eq!(
        model.update_composition("ni"),
        Some(ControlEffect::CompositionChanged {
            key: key.clone(),
            composition: Some("ni".into())
        })
    );
    assert_eq!(value(&model, &key), "a");
    assert_eq!(
        model.cancel_composition(),
        Some(ControlEffect::CompositionChanged {
            key: key.clone(),
            composition: None
        })
    );
    model.update_composition("に");
    assert_eq!(model.commit_composition(), changed(&key, "aに"));
}

/// Copy, cut and paste use both clipboard flavors; markup is reduced to its
/// text, keeping block breaks. Password text never reaches the clipboard.
#[test]
fn clipboard() {
    let (mut model, key) = focused("<textarea id=c>a&lt;b\n\"c' &amp;</textarea>");
    assert_eq!(model.copy_selection_payload(), None);
    model.key_down(ControlKey::SelectAll);
    let payload = model.copy_selection_payload().unwrap();
    assert_eq!(
        payload,
        ControlClipboardPayload {
            plain_text: Some("a<b\n\"c' &".into()),
            html: Some("<span>a&lt;b<br>&quot;c&#39; &amp;</span>".into()),
        }
    );
    let cut = model.cut_selection().unwrap();
    assert_eq!(cut.text, "a<b\n\"c' &");
    assert_eq!(value(&model, &key), "");
    let html_only = ControlClipboardPayload {
        plain_text: None,
        html: payload.html,
    };
    assert_eq!(
        model.paste_payload(&html_only),
        changed(&key, "a<b\n\"c' &")
    );
    assert_eq!(
        model.paste_payload(&ControlClipboardPayload::default()),
        None
    );

    let (mut secret, _) = focused("<input id=c type=password value=hunter2>");
    secret.key_down(ControlKey::SelectAll);
    assert_eq!(secret.copy_selection(), None);
    let (number, _) = focused("<input id=c type=number value=12>");
    assert_eq!(number.copy_selection(), None);
}

/// The HTML-to-text reduction: block tags break lines once, never at the
/// start, entities decode once, and an unterminated tag ends the text.
#[test]
fn html_paste_reduction() {
    for (html, text) in [
        ("<p>one</p><p>two</p>", "one\ntwo\n"),
        ("<br>x<br/><div></div>y<li >z", "x\ny\nz"),
        ("a&nbsp;&gt;&amp;lt;<b>b</b>", "a >&lt;b"),
        ("keep <unterminated", "keep "),
        ("<>x", "x"),
    ] {
        let payload = ControlClipboardPayload {
            plain_text: None,
            html: Some(html.into()),
        };
        assert_eq!(payload.preferred_text().as_deref(), Some(text), "{html}");
    }
}

/// A click places the caret at the nearest character; a double click selects
/// the word and a triple (or more) the line. Dragging extends from there.
#[test]
fn pointer_selection() {
    let metrics = ControlTextMetrics::default();
    let mut model = model("<textarea id=c>ab cd\nef_1 !!</textarea>");
    let key = key(&model, "c");
    assert_eq!(
        model.pointer_place(&key, 9.0, 0.0, metrics),
        selected(&key, 1, 1)
    );
    assert_eq!(
        model.pointer_select(&key, 8.0, 18.0, metrics, 2),
        selected(&key, 6, 10)
    );
    assert_eq!(
        model.pointer_select(&key, 40.0, 18.0, metrics, 2),
        selected(&key, 11, 13)
    );
    assert_eq!(
        model.pointer_select(&key, 16.0, 0.0, metrics, 2),
        selected(&key, 2, 3)
    );
    assert_eq!(
        model.pointer_select(&key, 8.0, 18.0, metrics, 7),
        selected(&key, 6, 13)
    );
    assert_eq!(
        model.pointer_drag(f64::NAN, -5.0, metrics),
        selected(&key, 6, 0)
    );
    model.pointer_release();
    assert_eq!(model.pointer_drag(0.0, 0.0, metrics), None);
    assert_eq!(
        model.pointer_drag_autoscroll(0.0, 0.0, 10.0, 10.0, metrics),
        None
    );
    assert_eq!(model.pointer_place("nope", 0.0, 0.0, metrics), None);

    let (mut empty, key) = focused("<input id=c>");
    assert_eq!(
        empty.pointer_select(&key, 50.0, 50.0, metrics, 2),
        selected(&key, 0, 0)
    );
}

/// Unusable metrics fall back to the defaults instead of dividing by zero or
/// producing non-finite offsets.
#[test]
fn unusable_metrics_are_replaced() {
    let broken = ControlTextMetrics {
        advance: 0.0,
        line_height: f64::NAN,
        inset_x: -1.0,
        inset_y: f64::INFINITY,
        caret_width: -3.0,
    };
    let (mut model, key) = focused("<input id=c value=abcdef>");
    assert_eq!(
        model.pointer_place(&key, 16.0, 0.0, broken),
        selected(&key, 2, 2)
    );
    let presentation = model
        .editor_presentation(&key, ControlRect::default(), broken)
        .unwrap();
    assert_eq!(
        presentation.viewport,
        ControlRect {
            x: 0.0,
            y: 0.0,
            width: 1.5,
            height: 18.0
        }
    );
}

/// Dragging past an edge scrolls toward it, no further than the content; only
/// a textarea scrolls vertically.
#[test]
fn drag_autoscroll() {
    let metrics = ControlTextMetrics::default();
    let long = format!("{}\nb\nc\nd\ne", "a".repeat(40));
    let mut model = model(&format!(
        "<textarea id=c>{long}</textarea><input id=i value={}>",
        "a".repeat(40)
    ));
    for (id, scrolls_down) in [("c", true), ("i", false)] {
        let key = key(&model, id);
        model.pointer_place(&key, 0.0, 0.0, metrics);
        model.pointer_drag_autoscroll(500.0, 500.0, 80.0, 36.0, metrics);
        let editor = model.editor(&key).unwrap();
        assert_eq!(editor.scroll_x, 24.0);
        assert_eq!(editor.scroll_y > 0.0, scrolls_down);
        model.pointer_drag_autoscroll(-500.0, -500.0, 80.0, 36.0, metrics);
        let editor = model.editor(&key).unwrap();
        assert_eq!((editor.scroll_x, editor.scroll_y), (0.0, 0.0));
        model.pointer_drag_autoscroll(40.0, 18.0, 80.0, 36.0, metrics);
        assert_eq!(model.editor(&key).unwrap().scroll_x, 0.0);
    }
}

/// The overlay scrolls to keep a focused caret visible and resets when
/// unfocused; the caret blinks on the shared half-second timeline.
#[test]
fn editor_presentation() {
    let metrics = ControlTextMetrics::default();
    let bounds = ControlRect {
        x: 0.0,
        y: 0.0,
        width: 56.0,
        height: 46.0,
    };
    let (mut model, key) = focused("<textarea id=c>abcdefghij\nk\nlmnopqrstu\nv</textarea>");
    // Select from the start to the end of the third line.
    model.set_selection(&key, 0, 23);
    let shown = model.editor_presentation(&key, bounds, metrics).unwrap();
    assert!(shown.scroll_x > 0.0 && shown.scroll_y > 0.0);
    assert_eq!(shown.selection.len(), 3);
    assert!(shown.caret.is_some());
    assert_eq!(shown.candidate_rect, None);
    // Back to the start: the view follows.
    model.set_selection(&key, 0, 0);
    let shown = model.editor_presentation(&key, bounds, metrics).unwrap();
    assert_eq!((shown.scroll_x, shown.scroll_y), (0.0, 0.0));
    assert!(shown.selection.is_empty());

    assert!(!model.advance_caret_blink(100));
    assert!(model.advance_caret_blink(450));
    let hidden = model.editor_presentation(&key, bounds, metrics).unwrap();
    assert_eq!(hidden.caret, None);

    model.update_composition("xy");
    let composing = model.editor_presentation(&key, bounds, metrics).unwrap();
    assert_eq!(composing.composition_underlines.len(), 1);
    assert_eq!(
        composing.candidate_rect,
        Some(ControlRect {
            x: 24.0,
            y: 23.0,
            width: 1.5,
            height: 18.0
        })
    );

    model.blur();
    let unfocused = model.editor_presentation(&key, bounds, metrics).unwrap();
    assert_eq!(unfocused.caret, None);
    assert_eq!((unfocused.scroll_x, unfocused.scroll_y), (0.0, 0.0));
}

/// Only text controls have an editor overlay; a single-line one never
/// scrolls vertically.
#[test]
fn presentation_is_for_text_controls() {
    let metrics = ControlTextMetrics::default();
    let mut model = model("<input id=c type=checkbox><input id=t value=a>");
    let (check, text) = (key(&model, "c"), key(&model, "t"));
    assert_eq!(
        model.editor_presentation(&check, ControlRect::default(), metrics),
        None
    );
    assert_eq!(
        model.editor_presentation("nope", ControlRect::default(), metrics),
        None
    );
    model.focus(&text);
    let shown = model
        .editor_presentation(&text, ControlRect::default(), metrics)
        .unwrap();
    assert_eq!(shown.scroll_y, 0.0);
}

/// An invalid message is retained per control, first invalid control takes
/// focus, and editing that control clears it.
#[test]
fn invalid_messages() {
    let mut model = model("<input id=c><input id=d>");
    let (first, second) = (key(&model, "c"), key(&model, "d"));
    assert_eq!(model.focus_first_invalid(), None);
    assert!(model.set_invalid(&second, "no"));
    assert!(!model.set_invalid("nope", "no"));
    assert_eq!(
        model.focus_first_invalid(),
        Some(ControlEffect::Focused(second.clone()))
    );
    model.clear_validation();
    assert_eq!(model.editor(&second).unwrap().invalid_message, None);
    assert_eq!(model.editor(&first).unwrap().invalid_message, None);
}

/// Replacing a selection with identical text twice records one undo step.
#[test]
fn identical_history_steps_are_merged() {
    let (mut model, key) = focused("<input id=c value=a>");
    for _ in 0..2 {
        model.key_down(ControlKey::SelectAll);
        model.text_input("a");
    }
    assert_eq!(model.undo(), changed(&key, "a"));
    assert_eq!(model.undo(), None);
}

/// Word movement and double-click selection stop cleanly at both ends,
/// including over leading and trailing spaces.
#[test]
fn words_at_the_edges() {
    let (mut model, key) = focused("<input id=c value='  ab  '>");
    let mut go = |forward| {
        model.accessibility_action(ControlAccessibilityAction::Move {
            forward,
            unit: ControlNavigationUnit::Word,
            extend: false,
        })
    };
    assert_eq!(go(true), selected(&key, 6, 6));
    assert_eq!(go(false), selected(&key, 2, 2));
    assert_eq!(go(false), selected(&key, 0, 0));
    assert_eq!(go(false), selected(&key, 0, 0));
    assert_eq!(go(true), selected(&key, 2, 2));
    let metrics = ControlTextMetrics::default();
    assert_eq!(
        model.pointer_select(&key, 0.0, 0.0, metrics, 2),
        selected(&key, 0, 2)
    );
}
