//! The checker, one seeded fault at a time, each beside its clean control.

use mosaic_a11y_check::{check, expected_focus_order, visible, Finding, Problem};
use mosaic_semantics::{
    authored_name, authored_shown, authored_text, ActionKind, ContainerRole, HeadingLevel, Limits,
    Name, Node, NodeId, RiskClass, Role, SemanticTree, States, DEFAULT_MAX_DEPTH,
};

fn screen() -> (SemanticTree, NodeId) {
    let mut tree = SemanticTree::new(1, Limits::default());
    let root = tree
        .insert(None, Node::container(ContainerRole::Group))
        .unwrap();
    (tree, root)
}

fn disabled() -> States {
    States {
        disabled: true,
        ..States::default()
    }
}

fn hidden() -> States {
    States {
        hidden: true,
        ..States::default()
    }
}

/// Run the checker with the host walking the right order.
fn problems(tree: &SemanticTree) -> Vec<Problem> {
    check(tree, &expected_focus_order(tree))
        .into_iter()
        .map(|f| f.problem)
        .collect()
}

#[test]
fn a_named_button_is_clean() {
    let (mut tree, root) = screen();
    let save = tree
        .insert(Some(root), Node::button(authored_name!("Save")))
        .unwrap();
    assert_eq!(expected_focus_order(&tree), [save]);
    assert_eq!(problems(&tree), []);
}

/// UI96 brick 7's exit criterion: a button unnamed at run time fails. The type
/// system keeps a button from being *built* unnamed, so the way to lose a name
/// while running is to lose the label that supplied it.
#[test]
fn a_button_that_loses_its_label_while_running_is_unnamed() {
    let (mut tree, root) = screen();
    let label = tree
        .insert(Some(root), Node::named(Role::Text, authored_name!("Save")))
        .unwrap();
    let button = tree
        .insert(Some(root), Node::button(Name::labelled_by(label)))
        .unwrap();
    assert_eq!(problems(&tree), []);
    tree.remove(label).unwrap();
    assert_eq!(
        check(&tree, &[button]),
        [Finding {
            id: Some(button),
            problem: Problem::Unnamed
        }]
    );
}

/// A node can be disabled and unnamed: being disabled does not excuse it.
#[test]
fn a_disabled_button_must_still_be_named() {
    let (mut tree, root) = screen();
    let label = tree
        .insert(Some(root), Node::named(Role::Text, authored_name!("Save")))
        .unwrap();
    tree.insert(
        Some(root),
        Node::button(Name::labelled_by(label)).with_states(disabled()),
    )
    .unwrap();
    tree.remove(label).unwrap();
    assert_eq!(problems(&tree), [Problem::Unnamed]);
}

#[test]
fn each_interactive_role_needs_a_name_when_its_label_goes() {
    for role in [
        Role::Link,
        Role::TextField,
        Role::Checkbox,
        Role::Radio,
        Role::Switch,
        Role::Slider,
        Role::Image,
        Role::Dialog,
    ] {
        let (mut tree, root) = screen();
        let label = tree
            .insert(Some(root), Node::named(Role::Text, authored_name!("L")))
            .unwrap();
        let mut node = Node::named(role, Name::labelled_by(label))
            .with_declared_action(ActionKind::Focus, RiskClass::Safe);
        if role == Role::Link {
            node = node.with_action(ActionKind::Invoke);
        }
        tree.insert(Some(root), node).unwrap();
        tree.remove(label).unwrap();
        assert_eq!(problems(&tree), [Problem::Unnamed], "{role:?}");
    }
}

#[test]
fn role_and_actions_must_agree() {
    let (mut tree, root) = screen();
    let text = Node::named(Role::Text, authored_name!("Save"))
        .with_action(ActionKind::Invoke)
        .with_declared_action(ActionKind::Focus, RiskClass::Safe);
    tree.insert(Some(root), text).unwrap();
    assert_eq!(problems(&tree), [Problem::RoleActionMismatch]);

    let (mut tree, root) = screen();
    let dead = Node::named(Role::Button, authored_name!("Save"))
        .with_declared_action(ActionKind::Focus, RiskClass::Safe);
    tree.insert(Some(root), dead).unwrap();
    assert_eq!(problems(&tree), [Problem::NotInvokable]);
}

#[test]
fn an_enabled_operable_element_must_offer_focus() {
    let (mut tree, root) = screen();
    let unreachable =
        Node::named(Role::Button, authored_name!("Save")).with_action(ActionKind::Invoke);
    tree.insert(Some(root), unreachable).unwrap();
    assert_eq!(problems(&tree), [Problem::NotFocusable]);
    // Disabled, it is not expected to take focus.
    let id = tree.preorder()[1];
    tree.set_states(id, disabled()).unwrap();
    assert_eq!(problems(&tree), []);
}

#[test]
fn hidden_and_disabled_elements_are_not_tab_stops() {
    let (mut tree, root) = screen();
    let group = tree
        .insert(
            Some(root),
            Node::container(ContainerRole::Group).with_states(hidden()),
        )
        .unwrap();
    let under = tree
        .insert(Some(group), Node::button(authored_name!("Under")))
        .unwrap();
    let off = tree
        .insert(
            Some(root),
            Node::button(authored_name!("Off")).with_states(disabled()),
        )
        .unwrap();
    let on = tree
        .insert(Some(root), Node::button(authored_name!("On")))
        .unwrap();
    assert_eq!(visible(&tree), [root, off, on]);
    assert_eq!(expected_focus_order(&tree), [on]);
    for wrong in [under, off] {
        assert_eq!(
            check(&tree, &[wrong, on]),
            [Finding {
                id: Some(wrong),
                problem: Problem::ExtraInFocusOrder
            }]
        );
    }
}

#[test]
fn every_way_a_focus_order_can_be_wrong_is_found() {
    let (mut tree, root) = screen();
    let a = tree
        .insert(Some(root), Node::button(authored_name!("A")))
        .unwrap();
    let b = tree
        .insert(Some(root), Node::button(authored_name!("B")))
        .unwrap();
    let text = tree
        .insert(Some(root), Node::named(Role::Text, authored_name!("T")))
        .unwrap();
    let report = |order: &[NodeId]| -> Vec<(Option<NodeId>, Problem)> {
        check(&tree, order)
            .into_iter()
            .map(|f| (f.id, f.problem))
            .collect()
    };
    assert_eq!(report(&[a, b]), []);
    assert_eq!(report(&[b, a]), [(Some(b), Problem::WrongFocusOrder)]);
    assert_eq!(report(&[a]), [(Some(b), Problem::MissingFromFocusOrder)]);
    assert_eq!(
        report(&[a, b, text]),
        [(Some(text), Problem::ExtraInFocusOrder)]
    );
    assert_eq!(
        report(&[a, b, a]),
        [(Some(a), Problem::RepeatedInFocusOrder)]
    );
    // A slice longer than the tree is refused whole, not walked.
    assert_eq!(report(&[a; 100]), [(None, Problem::FocusOrderTooLong)]);
}

#[test]
fn a_description_alone_does_not_name_anything() {
    let (mut tree, root) = screen();
    let label = tree
        .insert(Some(root), Node::named(Role::Text, authored_name!("L")))
        .unwrap();
    tree.insert(
        Some(root),
        Node::button(Name::labelled_by(label)).with_description(authored_text!("Saves")),
    )
    .unwrap();
    tree.remove(label).unwrap();
    assert_eq!(problems(&tree), [Problem::Unnamed]);
}

// ---- text and headings (UI97 brick 4) -------------------------------------

/// Headings at these levels, in reading order.
fn headings(levels: &[u8]) -> (SemanticTree, Vec<NodeId>) {
    let (mut tree, root) = screen();
    let ids = levels
        .iter()
        .map(|&n| {
            let level = HeadingLevel::new(n).unwrap();
            tree.insert(Some(root), Node::heading(authored_shown!("H"), level))
                .unwrap()
        })
        .collect();
    (tree, ids)
}

/// A node named by a label that is then removed: the only way an element of
/// a tree comes to have no text.
fn emptied(role: Role) -> (SemanticTree, NodeId) {
    let (mut tree, root) = screen();
    let label = tree
        .insert(Some(root), Node::text(authored_shown!("Label")))
        .unwrap();
    let node = tree
        .insert(Some(root), Node::named(role, Name::labelled_by(label)))
        .unwrap();
    tree.remove(label).unwrap();
    (tree, node)
}

#[test]
fn text_and_headings_in_order_are_clean() {
    let (tree, _) = headings(&[1, 2, 3, 3, 1, 2]);
    assert_eq!(problems(&tree), []);
}

#[test]
fn a_skipped_heading_level_is_reported_at_the_heading_that_skips() {
    let (tree, ids) = headings(&[1, 3, 3]);
    assert_eq!(
        check(&tree, &[]),
        [Finding {
            id: Some(ids[1]),
            problem: Problem::SkippedHeadingLevel
        }]
    );
    // After going back up, going down two is a skip again.
    let (tree, _) = headings(&[1, 2, 3, 1, 3]);
    assert_eq!(problems(&tree), [Problem::SkippedHeadingLevel]);
}

/// A component is often part of a larger page.
#[test]
fn the_first_heading_may_be_at_any_level() {
    for first in 1..=3 {
        let (tree, _) = headings(&[first]);
        assert_eq!(problems(&tree), [], "{first}");
    }
}

/// A heading nobody is shown does not count, either way.
#[test]
fn a_hidden_heading_neither_fills_a_gap_nor_makes_one() {
    let (mut tree, ids) = headings(&[1, 2, 3]);
    tree.set_states(ids[1], hidden()).unwrap();
    assert_eq!(problems(&tree), [Problem::SkippedHeadingLevel]);
}

#[test]
fn a_heading_with_no_level_is_reported() {
    let (mut tree, root) = screen();
    let id = tree
        .insert(Some(root), Node::named(Role::Heading, authored_name!("H")))
        .unwrap();
    assert_eq!(
        check(&tree, &[]),
        [Finding {
            id: Some(id),
            problem: Problem::NoHeadingLevel
        }]
    );
}

#[test]
fn text_with_nothing_to_show_is_reported() {
    let (tree, id) = emptied(Role::Text);
    assert_eq!(
        check(&tree, &[]),
        [Finding {
            id: Some(id),
            problem: Problem::EmptyText
        }]
    );
}

#[test]
fn a_heading_with_no_text_is_reported() {
    let (tree, id) = emptied(Role::Heading);
    let found = check(&tree, &[]);
    assert!(found.contains(&Finding {
        id: Some(id),
        problem: Problem::EmptyHeading
    }));
    // Built through `named`, so it has no level either.
    assert_eq!(found.len(), 2);
}

fn found(tree: &SemanticTree) -> Vec<(Option<NodeId>, Problem)> {
    let order = expected_focus_order(tree);
    check(tree, &order)
        .iter()
        .map(|f| (f.id, f.problem))
        .collect()
}

#[test]
fn an_empty_container_is_found_and_a_filled_one_is_not() {
    let mut tree = SemanticTree::new(1, Limits::default());
    let layout = || Node::container(ContainerRole::Group);
    let root = tree.insert(None, layout()).unwrap();
    assert_eq!(found(&tree), [(Some(root), Problem::EmptyContainer)]);
    let column = tree.insert(Some(root), layout()).unwrap();
    let group = tree
        .insert(Some(root), Node::group(authored_name!("G")))
        .unwrap();
    // Only the innermost empty ones: the root now holds something.
    assert_eq!(
        found(&tree),
        [
            (Some(column), Problem::EmptyContainer),
            (Some(group), Problem::EmptyContainer)
        ]
    );
    for at in [column, group] {
        tree.insert(Some(at), Node::text(authored_shown!("x")))
            .unwrap();
    }
    assert_eq!(found(&tree), []);
}

#[test]
fn a_group_whose_name_is_gone_is_found() {
    let mut tree = SemanticTree::new(1, Limits::default());
    let root = tree
        .insert(None, Node::container(ContainerRole::Group))
        .unwrap();
    let label = tree
        .insert(Some(root), Node::text(authored_shown!("L")))
        .unwrap();
    let group = tree
        .insert(Some(root), Node::group(Name::labelled_by(label)))
        .unwrap();
    tree.insert(Some(group), Node::text(authored_shown!("x")))
        .unwrap();
    assert_eq!(found(&tree), []);
    tree.remove(label).unwrap();
    assert_eq!(found(&tree), [(Some(group), Problem::EmptyGroupName)]);
}

/// The default tree refuses the level past the cap. A host that raises the
/// limit is told, once, at the first level past it.
#[test]
fn nesting_beyond_the_cap_is_found_when_a_host_allows_it() {
    let limits = Limits {
        max_depth: DEFAULT_MAX_DEPTH + 3,
        ..Limits::default()
    };
    let mut tree = SemanticTree::new(1, limits);
    let layout = || Node::container(ContainerRole::Group);
    let mut at = tree.insert(None, layout()).unwrap();
    let mut chain = vec![at];
    for _ in 1..DEFAULT_MAX_DEPTH {
        at = tree.insert(Some(at), layout()).unwrap();
        chain.push(at);
    }
    let leaf = tree
        .insert(Some(at), Node::text(authored_shown!("x")))
        .unwrap();
    // One past the cap.
    assert_eq!(found(&tree), [(Some(leaf), Problem::TooDeeplyNested)]);
    tree.remove(leaf).unwrap();
    // Exactly at it: nothing but the empty innermost container.
    assert_eq!(found(&tree), [(Some(at), Problem::EmptyContainer)]);
    let past = tree.insert(Some(at), layout()).unwrap();
    let further = tree.insert(Some(past), layout()).unwrap();
    assert_eq!(
        found(&tree),
        [
            (Some(past), Problem::TooDeeplyNested),
            (Some(further), Problem::EmptyContainer)
        ]
    );
}
