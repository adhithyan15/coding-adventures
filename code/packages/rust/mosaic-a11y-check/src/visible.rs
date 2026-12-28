//! The part of the tree anyone can perceive, and the order Tab should take.

use std::collections::{BTreeMap, BTreeSet};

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

/// [`visible`], each node with its level, the root being 1.
///
/// A presented node's parent is presented and comes first, so one pass fills
/// the levels in without walking up (CWE-407).
pub(crate) fn visible_with_depth(tree: &SemanticTree) -> Vec<(NodeId, u32)> {
    let mut depths = BTreeMap::new();
    visible(tree)
        .into_iter()
        .map(|id| {
            let parent = tree.parent(id).ok().flatten();
            let above: u32 = parent.and_then(|p| depths.get(&p).copied()).unwrap_or(0);
            let depth = above.saturating_add(1);
            depths.insert(id, depth);
            (id, depth)
        })
        .collect()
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
