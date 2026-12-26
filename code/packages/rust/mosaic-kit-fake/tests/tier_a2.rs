//! UI96 brick 7's exit criteria, and what a person can do to a mounted screen.

mod common;

use common::*;
use mosaic_a11y_check::{check, lines, Problem};
use mosaic_kit::authored_name;
use mosaic_kit_fake::{Ignored, Key, KitError, Mounted, Press, RecordKind};
use mosaic_semantics::{Limits, NodeId, TreeError};

#[test]
fn mount_press_one_dispatch_and_a_disabled_button_none() {
    let sink = Sink::default();
    let mut ui = mount(vec![save(false)], &sink);
    let id = ui.buttons()[0];
    assert_eq!(lines(ui.tree()), ["Save, button"]);
    assert_eq!(ui.press(id), Ok(Press::Dispatched));
    assert_eq!(*sink.seen.borrow(), ["onSave"]);

    let sink = Sink::default();
    let mut ui = mount(vec![save(true)], &sink);
    let id = ui.buttons()[0];
    assert_eq!(lines(ui.tree()), ["Save, button, dimmed"]);
    assert_eq!(ui.press(id), Ok(Press::Ignored(Ignored::Disabled)));
    assert!(sink.seen.borrow().is_empty());
    assert_eq!(ui.log()[0].kind, RecordKind::Ignored(Ignored::Disabled));
}

#[test]
fn a_mounted_screen_passes_the_checker() {
    let ui = mount(
        vec![
            save(false),
            save(true),
            button(authored_name!("Send"), false, "onSend"),
        ],
        &Sink::default(),
    );
    assert_eq!(check(ui.tree(), &ui.focus_order()), []);
    // And the order is the one the checker would refuse to see changed.
    let mut reversed = ui.focus_order();
    reversed.reverse();
    assert_eq!(
        check(ui.tree(), &reversed)[0].problem,
        Problem::WrongFocusOrder
    );
}

#[test]
fn tab_walks_the_enabled_buttons_both_ways_and_wraps() {
    let sink = Sink::default();
    let mut ui = mount(
        vec![
            button(authored_name!("A"), false, "a"),
            button(authored_name!("B"), true, "b"),
            button(authored_name!("C"), false, "c"),
        ],
        &sink,
    );
    let [a, _, c] = ui.buttons() else { panic!() };
    let (a, c) = (*a, *c);
    assert_eq!(ui.key(Key::Enter), Ok(None), "nothing is focused yet");
    for want in [a, c, a] {
        ui.key(Key::Tab).unwrap();
        assert_eq!(ui.focused(), Some(want));
        assert!(ui.tree().get(want).unwrap().states().focused);
    }
    ui.key(Key::ShiftTab).unwrap();
    assert_eq!(ui.focused(), Some(c));
    assert!(!ui.tree().get(a).unwrap().states().focused);
    assert_eq!(ui.key(Key::Space), Ok(Some(Press::Dispatched)));
    assert_eq!(ui.key(Key::Enter), Ok(Some(Press::Dispatched)));
    assert_eq!(*sink.seen.borrow(), ["c", "c"]);
}

#[test]
fn shift_tab_starts_at_the_end_and_an_empty_order_focuses_nothing() {
    let mut ui = mount(vec![save(false), save(false)], &Sink::default());
    ui.key(Key::ShiftTab).unwrap();
    assert_eq!(ui.focused(), Some(ui.buttons()[1]));
    let mut ui = mount(vec![save(true)], &Sink::default());
    ui.key(Key::Tab).unwrap();
    assert_eq!(ui.focused(), None);
}

#[test]
fn disabling_hiding_or_removing_the_focused_button_drops_focus() {
    let sink = Sink::default();
    for change in 0..3 {
        let mut ui = mount(vec![save(false), save(false)], &sink);
        let id = ui.buttons()[0];
        ui.key(Key::Tab).unwrap();
        match change {
            0 => ui.set_disabled(id, true).unwrap(),
            1 => ui.set_hidden(id, true).unwrap(),
            _ => ui.remove(id).unwrap(),
        }
        assert_eq!(ui.focused(), None, "{change}");
        assert_eq!(ui.key(Key::Enter), Ok(None));
    }
    assert!(sink.seen.borrow().is_empty());
}

#[test]
fn a_change_elsewhere_keeps_focus() {
    let mut ui = mount(vec![save(false), save(false)], &Sink::default());
    let (first, second) = (ui.buttons()[0], ui.buttons()[1]);
    ui.key(Key::Tab).unwrap();
    ui.set_disabled(second, true).unwrap();
    assert_eq!(ui.focused(), Some(first));
    assert!(ui.tree().get(first).unwrap().states().focused);
    ui.set_disabled(second, false).unwrap();
    ui.remove(second).unwrap();
    assert_eq!(ui.focused(), Some(first));
}

#[test]
fn hidden_buttons_and_hidden_parents_dispatch_nothing() {
    let sink = Sink::default();
    let mut ui = mount(vec![save(false)], &sink);
    let id = ui.buttons()[0];
    ui.set_hidden(ui.root(), true).unwrap();
    assert_eq!(ui.press(id), Ok(Press::Ignored(Ignored::Hidden)));
    assert!(sink.seen.borrow().is_empty());
    ui.set_hidden(ui.root(), false).unwrap();
    assert_eq!(ui.press(id), Ok(Press::Dispatched));
}

#[test]
fn removed_foreign_and_unpressable_ids_are_typed_errors() {
    let sink = Sink::default();
    let mut ui = mount(vec![save(false)], &sink);
    let id = ui.buttons()[0];
    let root = ui.root();
    assert_eq!(ui.press(root), Err(KitError::NotPressable));
    assert_eq!(
        ui.press(NodeId::from_parts(9, 0, 0)),
        Err(KitError::Tree(TreeError::ForeignTree))
    );
    ui.remove(id).unwrap();
    assert!(ui.buttons().is_empty());
    let stale = Err(KitError::Tree(TreeError::Stale));
    assert_eq!(ui.press(id), stale);
    assert_eq!(ui.set_disabled(id, false).err(), stale.err());
    assert_eq!(ui.remove(id).err(), stale.err());
    assert!(sink.seen.borrow().is_empty() && ui.log().is_empty());
}

#[test]
fn a_screen_past_the_node_limit_is_refused() {
    let limits = Limits {
        max_nodes: 3,
        ..Limits::default()
    };
    let mount_n = |n: usize| {
        Mounted::new(
            1,
            limits,
            std::iter::repeat_with(|| save(false)).take(n),
            Clock::default(),
            Sink::default(),
        )
        .map(|ui| ui.buttons().len())
    };
    assert_eq!(mount_n(2).unwrap(), 2);
    assert_eq!(
        mount_n(3).unwrap_err(),
        KitError::Tree(TreeError::TooManyNodes { limit: 3 })
    );
    // An endless source ends at the limit, too.
    assert!(mount_n(usize::MAX).is_err());
}

/// `disabled` is not inherited yet, so disabling the group is refused rather
/// than leaving a working button inside something that says it is disabled.
#[test]
fn only_a_button_can_be_disabled() {
    let sink = Sink::default();
    let mut ui = mount(vec![save(false)], &sink);
    let (root, id) = (ui.root(), ui.buttons()[0]);
    assert_eq!(ui.set_disabled(root, true), Err(KitError::NotPressable));
    assert!(!ui.tree().get(root).unwrap().states().disabled);
    assert_eq!(ui.press(id), Ok(Press::Dispatched));
}
