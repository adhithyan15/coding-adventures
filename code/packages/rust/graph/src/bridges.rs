//! Iterative bridge detection for an undirected Graph.

use std::collections::{BTreeSet, HashMap};

use crate::graph::Graph;

struct Frame {
    node: String,
    parent: Option<String>,
    neighbors: Vec<String>,
    next: usize,
}

/// Return canonical `(smaller, larger)` endpoint pairs whose removal
/// increases the number of connected components.
///
/// Zero-weight edges are present edges; self-loops are never bridges.
pub fn bridges(graph: &Graph) -> BTreeSet<(String, String)> {
    let mut discovery = HashMap::<String, usize>::new();
    let mut low = HashMap::<String, usize>::new();
    let mut result = BTreeSet::new();
    let mut tick = 0;

    for root in graph.nodes() {
        if discovery.contains_key(&root) {
            continue;
        }
        discovery.insert(root.clone(), tick);
        low.insert(root.clone(), tick);
        tick += 1;
        let mut stack = vec![Frame {
            neighbors: graph.neighbors(&root).expect("listed node must exist"),
            node: root,
            parent: None,
            next: 0,
        }];

        while let Some(frame) = stack.last_mut() {
            if frame.next == frame.neighbors.len() {
                let finished = stack.pop().expect("a frame was present");
                if let Some(parent) = finished.parent {
                    let child_low = low[&finished.node];
                    let parent_low = low.get_mut(&parent).expect("parent was discovered");
                    *parent_low = (*parent_low).min(child_low);
                    if child_low > discovery[&parent] {
                        let pair = if parent < finished.node {
                            (parent, finished.node)
                        } else {
                            (finished.node, parent)
                        };
                        result.insert(pair);
                    }
                }
                continue;
            }

            let neighbor = frame.neighbors[frame.next].clone();
            frame.next += 1;
            let node = frame.node.clone();
            if neighbor == node || frame.parent.as_deref() == Some(neighbor.as_str()) {
                continue;
            }
            if !discovery.contains_key(&neighbor) {
                discovery.insert(neighbor.clone(), tick);
                low.insert(neighbor.clone(), tick);
                tick += 1;
                stack.push(Frame {
                    neighbors: graph
                        .neighbors(&neighbor)
                        .expect("listed neighbor must exist"),
                    node: neighbor,
                    parent: Some(node),
                    next: 0,
                });
            } else {
                let seen = discovery[&neighbor];
                let node_low = low.get_mut(&node).expect("node was discovered");
                *node_low = (*node_low).min(seen);
            }
        }
    }

    result
}
