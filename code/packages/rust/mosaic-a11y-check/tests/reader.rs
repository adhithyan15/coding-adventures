//! What the reader says.

use mosaic_a11y_check::{lines, transcript, MAX_SUFFIX_BYTES};
use mosaic_semantics::{
    authored_name, authored_shown, Checked, ContainerRole, HeadingLevel, Limits, Name, NameSlot,
    Node, NodeId, Origin, Role, SemanticTree, States,
};

fn screen() -> (SemanticTree, NodeId) {
    let mut tree = SemanticTree::new(1, Limits::default());
    let root = tree
        .insert(None, Node::container(ContainerRole::Group))
        .unwrap();
    (tree, root)
}

#[test]
fn a_button_and_a_disabled_button() {
    let (mut tree, root) = screen();
    let save = tree
        .insert(Some(root), Node::button(authored_name!("Save")))
        .unwrap();
    assert_eq!(lines(&tree), ["Save, button"]);
    tree.set_states(
        save,
        States {
            disabled: true,
            ..States::default()
        },
    )
    .unwrap();
    assert_eq!(lines(&tree), ["Save, button, dimmed"]);
    assert_eq!(transcript(&tree)[0].id, save);
}

#[test]
fn every_state_is_said_in_a_fixed_order() {
    let (mut tree, root) = screen();
    let states = States {
        disabled: true,
        selected: Some(true),
        checked: Some(Checked::Mixed),
        expanded: Some(false),
        busy: true,
        invalid: true,
        read_only: true,
        required: true,
        focused: true,
        ..States::default()
    };
    tree.insert(
        Some(root),
        Node::named(Role::Checkbox, authored_name!("All")).with_states(states),
    )
    .unwrap();
    assert_eq!(
        lines(&tree),
        ["All, checkbox, dimmed, selected, mixed, collapsed, busy, invalid, read only, required"]
    );
}

#[test]
fn a_secret_node_does_not_say_what_follows_from_its_value() {
    let (mut tree, root) = screen();
    let states = States {
        selected: Some(true),
        checked: Some(Checked::On),
        expanded: Some(true),
        invalid: true,
        required: true,
        ..States::default()
    };
    tree.insert(
        Some(root),
        Node::named(Role::TextField, authored_name!("Password"))
            .sensitive()
            .with_states(states),
    )
    .unwrap();
    assert_eq!(lines(&tree), ["Password, text field, required"]);
}

#[test]
fn every_role_has_words_or_is_silently_named() {
    for &role in Role::ALL {
        let (mut tree, root) = screen();
        tree.insert(Some(root), Node::named(role, authored_name!("N")))
            .unwrap();
        let said = lines(&tree);
        let quiet = matches!(role, Role::Text | Role::Group | Role::ListItem);
        assert_eq!(said.len(), 1, "{role:?}");
        assert_eq!(said[0] == "N", quiet, "{role:?}: {}", said[0]);
        assert!(said[0].starts_with('N'));
    }
}

#[test]
fn hidden_and_nameless_things_are_silent_and_a_lost_label_is_not_invented() {
    let (mut tree, root) = screen();
    tree.insert(Some(root), Node::decorative_image()).unwrap();
    let hidden = tree
        .insert(
            Some(root),
            Node::container(ContainerRole::List).with_states(States {
                hidden: true,
                ..States::default()
            }),
        )
        .unwrap();
    tree.insert(Some(hidden), Node::button(authored_name!("Secret")))
        .unwrap();
    let label = tree
        .insert(Some(root), Node::named(Role::Text, authored_name!("L")))
        .unwrap();
    tree.insert(Some(root), Node::button(Name::labelled_by(label)))
        .unwrap();
    tree.remove(label).unwrap();
    assert_eq!(lines(&tree), ["button"]);
}

/// The line can hold a user's text, so `Debug` must not.
#[test]
fn debug_never_holds_the_line() {
    let (mut tree, root) = screen();
    let name = NameSlot::declare("label")
        .name("hunter2", Origin::User)
        .unwrap();
    tree.insert(Some(root), Node::button(name)).unwrap();
    let said = transcript(&tree);
    assert_eq!(said[0].line(), "hunter2, button");
    assert!(!format!("{said:?}").contains("hunter2"));
}

/// Every role with every combination of states: nothing adds more than
/// `MAX_SUFFIX_BYTES` after the name, and something adds exactly that.
#[test]
fn the_longest_suffix_is_the_stated_one() {
    let name = "N";
    let mut longest = 0;
    for &role in Role::ALL {
        for bits in 0..(1u32 << 6) {
            for checked in [
                None,
                Some(Checked::On),
                Some(Checked::Off),
                Some(Checked::Mixed),
            ] {
                for expanded in [None, Some(true), Some(false)] {
                    let on = |bit: u32| bits & (1 << bit) != 0;
                    let states = States {
                        disabled: on(0),
                        selected: Some(on(1)),
                        checked,
                        expanded,
                        busy: on(2),
                        invalid: on(3),
                        read_only: on(4),
                        required: on(5),
                        ..States::default()
                    };
                    // A heading also says its level.
                    let mut nodes = vec![Node::named(role, authored_name!("N"))];
                    if role == Role::Heading {
                        nodes.extend(
                            HeadingLevel::ALL
                                .iter()
                                .map(|&level| Node::heading(authored_shown!("N"), level)),
                        );
                    }
                    for node in nodes {
                        let mut tree = SemanticTree::new(1, Limits::default());
                        tree.insert(None, node.with_states(states)).unwrap();
                        longest = longest.max(lines(&tree)[0].len() - name.len());
                    }
                }
            }
        }
    }
    assert_eq!(longest, MAX_SUFFIX_BYTES);
}

#[test]
fn text_is_read_as_it_is_and_a_heading_says_its_level() {
    let (mut tree, root) = screen();
    tree.insert(
        Some(root),
        Node::heading(authored_shown!("Code 39"), HeadingLevel::One),
    )
    .unwrap();
    tree.insert(Some(root), Node::text(authored_shown!("Bars.")))
        .unwrap();
    let states = States {
        busy: true,
        ..States::default()
    };
    tree.insert(
        Some(root),
        Node::heading(authored_shown!("Result"), HeadingLevel::Three).with_states(states),
    )
    .unwrap();
    assert_eq!(
        lines(&tree),
        [
            "Code 39, heading, level 1",
            "Bars.",
            "Result, heading, level 3, busy"
        ]
    );
}
