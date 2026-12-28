//! `Text` and `Heading` as an agent meets them (UI97 brick 4): it sees each
//! one, reads its name if the grant covers where the words came from, knows a
//! heading's level, and can do nothing to either.

mod common;

use common::*;
use mosaic_agent::*;
use mosaic_semantics::{
    authored_shown, ActionKind, HeadingLevel, Limits, NameSlot, Node, Origin, Provenance, Role,
    ShownText, TextClasses, ViewText,
};

fn remote(raw: &str) -> ShownText {
    NameSlot::declare("content")
        .shown(raw, Origin::Remote)
        .unwrap()
}

/// An authored heading, a bound text and a bound heading.
fn page() -> (Host, [mosaic_semantics::NodeId; 3]) {
    let mut host = Host::new(1, Limits::default());
    let root = host.root();
    let title = host.add(
        root,
        Node::heading(authored_shown!("Invoices"), HeadingLevel::One),
    );
    let body = host.add(root, Node::text(remote("Total: 40")));
    let section = host.add(root, Node::heading(remote("Acme"), HeadingLevel::Three));
    (host, [title, body, section])
}

/// Each node of a snapshot as role, name (`None` when withheld) and level.
fn seen(snapshot: &Snapshot) -> Vec<(Role, Option<String>, Option<HeadingLevel>)> {
    snapshot
        .nodes
        .iter()
        .map(|node| {
            let name = match &node.name {
                Some(ViewText::Shown { text, .. }) => Some(text.to_string()),
                _ => None,
            };
            (node.role, name, node.level)
        })
        .collect()
}

#[test]
fn an_agent_reads_names_and_levels_it_is_granted() {
    let (host, _) = page();
    let (mut surface, ..) = surface(host);
    let snapshot = surface.snapshot(&mut grant(full())).unwrap();
    let text = |s: &str| Some(s.to_owned());
    assert_eq!(
        seen(&snapshot)[1..],
        [
            (Role::Heading, text("Invoices"), Some(HeadingLevel::One)),
            (Role::Text, text("Total: 40"), None),
            (Role::Heading, text("Acme"), Some(HeadingLevel::Three)),
        ]
    );
    // Nothing is offered on any of them.
    assert!(snapshot.nodes.iter().all(|node| node.actions.is_empty()));
}

/// A level is structure, not content: it is served where the name is not.
#[test]
fn bound_words_are_withheld_and_the_level_is_not() {
    let (host, _) = page();
    let (mut surface, ..) = surface(host);
    let mut spec = full();
    spec.text = TextClasses::default();
    let snapshot = surface.snapshot(&mut grant(spec)).unwrap();
    assert_eq!(
        seen(&snapshot)[1..],
        [
            (
                Role::Heading,
                Some("Invoices".to_owned()),
                Some(HeadingLevel::One)
            ),
            (Role::Text, None, None),
            (Role::Heading, None, Some(HeadingLevel::Three)),
        ]
    );
    assert_eq!(
        snapshot.nodes[2].name,
        Some(ViewText::Withheld {
            provenance: Provenance::Remote
        })
    );
}

#[test]
fn there_is_nothing_an_agent_can_do_to_text_or_a_heading() {
    let (host, ids) = page();
    let (mut surface, ..) = surface(host);
    let mut grant = grant(full());
    for id in ids {
        for &action in ActionKind::ALL {
            assert_eq!(
                surface.act(&mut grant, id, action),
                Ok(ActOutcome::OutOfGrant)
            );
        }
    }
    assert!(surface.host().sent.is_empty() && surface.host().focused.is_empty());
}

/// Long text counts against the grant's text budget like any other name.
#[test]
fn shown_text_counts_against_the_snapshot_budget() {
    let (host, _) = page();
    let (mut surface, ..) = surface(host);
    let mut spec = full();
    // "Invoices" (8) + "Total: 40" (9) + "Acme" (4).
    spec.budget.max_snapshot_text_bytes = 21;
    assert!(surface.snapshot(&mut grant(spec.clone())).is_ok());
    spec.budget.max_snapshot_text_bytes = 20;
    assert_eq!(
        surface.snapshot(&mut grant(spec)),
        Err(SnapshotRefusal::TooLarge)
    );
}
