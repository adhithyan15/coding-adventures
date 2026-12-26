//! The one eligibility rule, and the actor a sink is told.

use mosaic_kit::{
    eligibility, is_presented, Actor, DispatchSink, EventName, Ineligible, NoAgent, SinkRefused,
};
use mosaic_semantics::{
    authored_name, ContainerRole, Limits, Name, Node, NodeId, Role, SemanticTree, States, TreeError,
};

fn screen() -> (SemanticTree, NodeId, NodeId, NodeId) {
    let mut tree = SemanticTree::new(1, Limits::default());
    let root = tree
        .insert(None, Node::container(ContainerRole::Group))
        .unwrap();
    let group = tree
        .insert(Some(root), Node::container(ContainerRole::Group))
        .unwrap();
    let save = tree
        .insert(Some(group), Node::button(authored_name!("Save")))
        .unwrap();
    (tree, root, group, save)
}

fn set(tree: &mut SemanticTree, id: NodeId, change: impl FnOnce(&mut States)) {
    let mut states = tree.get(id).unwrap().states();
    change(&mut states);
    tree.set_states(id, states).unwrap();
}

fn dialog(name: Name) -> Node {
    Node::named(Role::Dialog, name).modal()
}

#[test]
fn an_enabled_presented_named_element_is_eligible() {
    let (tree, _, _, save) = screen();
    assert_eq!(eligibility(&tree, save), Ok(Ok(())));
    assert_eq!(is_presented(&tree, save), Ok(true));
}

#[test]
fn hidden_and_disabled_count_from_anything_around() {
    for at in 0..3 {
        let (mut tree, root, group, save) = screen();
        let target = [root, group, save][at];
        set(&mut tree, target, |s| s.disabled = true);
        assert_eq!(eligibility(&tree, save), Ok(Err(Ineligible::Disabled)));
        // Hidden is reported first.
        set(&mut tree, target, |s| s.hidden = true);
        assert_eq!(eligibility(&tree, save), Ok(Err(Ineligible::Hidden)));
        assert_eq!(is_presented(&tree, save), Ok(false));
    }
}

#[test]
fn a_lost_label_refuses() {
    let (mut tree, root, _, save) = screen();
    let label = tree
        .insert(Some(root), Node::button(authored_name!("Label")))
        .unwrap();
    let named = tree
        .insert(Some(root), Node::button(Name::labelled_by(label)))
        .unwrap();
    assert_eq!(eligibility(&tree, named), Ok(Ok(())));
    tree.remove(label).unwrap();
    assert_eq!(eligibility(&tree, named), Ok(Err(Ineligible::Unnamed)));
    assert_eq!(eligibility(&tree, save), Ok(Ok(())));
}

#[test]
fn only_what_the_innermost_presented_modal_holds_is_eligible() {
    let (mut tree, root, _, save) = screen();
    let first = tree
        .insert(Some(root), dialog(authored_name!("One")))
        .unwrap();
    let in_first = tree
        .insert(Some(first), Node::button(authored_name!("A")))
        .unwrap();
    assert_eq!(eligibility(&tree, save), Ok(Err(Ineligible::Blocked)));
    assert_eq!(eligibility(&tree, root), Ok(Err(Ineligible::Blocked)));
    assert_eq!(eligibility(&tree, in_first), Ok(Ok(())));
    assert_eq!(eligibility(&tree, first), Ok(Ok(())));

    let inner = tree
        .insert(Some(first), dialog(authored_name!("Two")))
        .unwrap();
    let in_inner = tree
        .insert(Some(inner), Node::button(authored_name!("B")))
        .unwrap();
    assert_eq!(eligibility(&tree, in_first), Ok(Err(Ineligible::Blocked)));
    assert_eq!(eligibility(&tree, in_inner), Ok(Ok(())));

    // A hidden modal holds nothing back.
    set(&mut tree, first, |s| s.hidden = true);
    assert_eq!(eligibility(&tree, save), Ok(Ok(())));
}

#[test]
fn a_dead_or_foreign_reference_is_the_trees_error() {
    let (mut tree, _, _, save) = screen();
    assert_eq!(
        eligibility(&tree, NodeId::from_parts(9, 0, 0)),
        Err(TreeError::ForeignTree)
    );
    tree.remove(save).unwrap();
    assert_eq!(eligibility(&tree, save), Err(TreeError::Stale));
    assert_eq!(is_presented(&tree, save), Err(TreeError::Stale));
}

/// A sink of an application with no agent can only ever be told "a person".
#[test]
fn a_sink_is_told_who() {
    struct Seen(Vec<bool>);
    impl DispatchSink<NoAgent> for Seen {
        fn dispatch(&mut self, _: &EventName, actor: &Actor<NoAgent>) -> Result<(), SinkRefused> {
            self.0.push(matches!(actor, Actor::Person));
            Ok(())
        }
    }
    let mut seen = Seen(Vec::new());
    let event = EventName::new("onSave").unwrap();
    seen.dispatch(&event, &Actor::Person).unwrap();
    assert_eq!(seen.0, [true]);
}
