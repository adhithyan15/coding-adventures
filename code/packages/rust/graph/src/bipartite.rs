//! Two-color an undirected graph without recursive traversal.
//!
//! A connected component is bipartite precisely when every edge joins nodes
//! with opposite colors. Starting a new queue for each uncolored node also
//! checks disconnected components and isolated nodes. The graph's neighbor
//! query represents edges by presence, so zero-weight edges participate.

use std::collections::{BTreeMap, VecDeque};

use crate::graph::Graph;

/// Return whether all components of `graph` admit a two-coloring.
///
/// Empty graphs are bipartite. A self-loop cannot have opposite endpoint
/// colors and therefore returns `false`. The function only reads `graph`.
pub fn is_bipartite(graph: &Graph) -> bool {
    let mut colors: BTreeMap<String, bool> = BTreeMap::new();

    for root in graph.nodes() {
        if colors.contains_key(&root) {
            continue;
        }
        colors.insert(root.clone(), false);
        let mut queue = VecDeque::from([root]);

        while let Some(node) = queue.pop_front() {
            let color = colors[&node];
            // Every queued label came from `nodes` or `neighbors`; a missing
            // node here would violate Graph's own adjacency invariant.
            for neighbor in graph.neighbors(&node).expect("queued node must exist") {
                match colors.get(&neighbor) {
                    Some(other) if *other == color => return false,
                    Some(_) => {}
                    None => {
                        colors.insert(neighbor.clone(), !color);
                        queue.push_back(neighbor);
                    }
                }
            }
        }
    }

    true
}
