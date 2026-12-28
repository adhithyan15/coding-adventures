//! `Column`, `Row` and `Group` as an agent meets them (UI97 brick 5): it sees
//! the structure, children in reading order, a group's name if the grant
//! covers where the words came from, and can do nothing to any of them.

mod common;

use common::*;
use mosaic_agent::*;
use mosaic_semantics::{
    authored_name, authored_shown, ActionKind, Limits, NameSlot, Node, NodeId, Origin, Provenance,
    Role, TextClasses, ViewText,
};

/// A layout box holding an authored group, a bound group and a text.
fn page() -> (Host, [NodeId; 3]) {
    let mut host = Host::new(1, Limits::default());
    let root = host.root();
    let layout = host.group(root);
    let authored = host.add(layout, Node::group(authored_name!("Delivery")));
    let slot = NameSlot::declare("name");
    let bound = host.add(
        authored,
        Node::group(slot.name("Acme", Origin::Remote).unwrap()),
    );
    host.add(bound, Node::text(authored_shown!("Street")));
    host.add(layout, Node::text(authored_shown!("Total")));
    (host, [layout, authored, bound])
}

fn shown(name: &Option<ViewText>) -> Option<String> {
    match name {
        Some(ViewText::Shown { text, .. }) => Some(text.to_string()),
        _ => None,
    }
}

#[test]
fn an_agent_sees_the_structure_in_reading_order() {
    let (host, [layout, authored, bound]) = page();
    let (mut surface, ..) = surface(host);
    let snapshot = surface.snapshot(&mut grant(full())).unwrap();
    let seen: Vec<_> = snapshot
        .nodes
        .iter()
        .map(|node| (node.role, shown(&node.name)))
        .collect();
    let named = |role, name: &str| (role, Some(name.to_owned()));
    assert_eq!(
        seen,
        [
            (Role::Group, None),
            (Role::Group, None),
            named(Role::Group, "Delivery"),
            named(Role::Group, "Acme"),
            named(Role::Text, "Street"),
            named(Role::Text, "Total"),
        ]
    );
    let node = |id| snapshot.nodes.iter().find(|n| n.id == id).unwrap();
    assert_eq!(node(layout).children.len(), 2);
    assert_eq!(node(layout).children[0], authored);
    assert_eq!(node(authored).children, [bound]);
    assert_eq!(node(bound).parent, Some(authored));
    assert!(snapshot.nodes.iter().all(|node| node.actions.is_empty()));
}

#[test]
fn a_bound_group_name_is_withheld_without_the_grant() {
    let (host, [_, _, bound]) = page();
    let (mut surface, ..) = surface(host);
    let mut spec = full();
    spec.text = TextClasses::default();
    let snapshot = surface.snapshot(&mut grant(spec)).unwrap();
    let node = snapshot.nodes.iter().find(|n| n.id == bound).unwrap();
    assert_eq!(
        node.name,
        Some(ViewText::Withheld {
            provenance: Provenance::Remote
        })
    );
}

#[test]
fn every_action_on_a_container_is_out_of_grant() {
    let (host, ids) = page();
    let (mut surface, ..) = surface(host);
    let mut grant = grant(full());
    for id in ids {
        for &action in ActionKind::ALL {
            assert_eq!(
                surface.act(&mut grant, id, action),
                Ok(ActOutcome::OutOfGrant),
                "{action:?}"
            );
        }
    }
    assert!(surface.host().sent.is_empty() && surface.host().focused.is_empty());
}
