//! The part of the tree anyone can perceive, and the order Tab should take.

use std::collections::BTreeSet;

use mosaic_semantics::{ActionKind, NodeId, SemanticTree};

/// Every node that is presented, in reading order: a hidden node takes its
/// whole subtree with it.
///
/// One pass over `preorder`, where a parent always comes before its children,
/// so nothing recurses (CWE-674).
pub fn visible(tree: &SemanticTree) -> Vec<NodeId> {
    let mut hidden = BTreeSet::new();
    let mut out = Vec::new();
    for id in tree.preorder() {
        // `preorder` yields only live ids, so these lookups succeed.
        let own = tree.get(id).is_ok_and(|node| node.states().hidden);
        let inherited = tree
            .parent(id)
            .ok()
            .flatten()
            .is_some_and(|parent| hidden.contains(&parent));
        if own || inherited {
            hidden.insert(id);
        } else {
            out.push(id);
        }
    }
    out
}

/// The order Tab must walk (UI81): reading order, keeping the elements that are
/// presented, not disabled, and offer `focus`.
pub fn expected_focus_order(tree: &SemanticTree) -> Vec<NodeId> {
    visible(tree)
        .into_iter()
        .filter(|&id| {
            tree.get(id)
                .is_ok_and(|node| !node.states().disabled && node.risk(ActionKind::Focus).is_some())
        })
        .collect()
}
