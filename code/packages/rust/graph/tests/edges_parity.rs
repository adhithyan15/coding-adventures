//! The oracle starts with the caller's raw edges, not either storage layout.
//! This makes insertion order a tested input rather than a hidden assumption.

use std::collections::BTreeMap;

use graph::{Graph, GraphRepr, WeightedEdge};

const NODES: [&str; 4] = ["a", "b", "c", "d"];
const PAIRS: [(usize, usize); 10] = [
    (0, 0),
    (0, 1),
    (0, 2),
    (0, 3),
    (1, 1),
    (1, 2),
    (1, 3),
    (2, 2),
    (2, 3),
    (3, 3),
];

fn expected(raw: &[(&str, &str, f64)]) -> Vec<WeightedEdge> {
    // This slice model deliberately does not call Graph's normalization helper.
    let mut latest = BTreeMap::new();
    for &(left, right, weight) in raw {
        let pair = if left <= right {
            (left, right)
        } else {
            (right, left)
        };
        latest.insert(pair, weight);
    }
    let mut edges: Vec<_> = latest
        .into_iter()
        .map(|((left, right), weight)| (left.to_owned(), right.to_owned(), weight))
        .collect();
    edges.sort_by(|left, right| {
        left.2
            .total_cmp(&right.2)
            .then_with(|| left.0.cmp(&right.0))
            .then_with(|| left.1.cmp(&right.1))
    });
    edges
}

fn check(order: &[&str; 4], raw: &[(&str, &str, f64)]) {
    let oracle = expected(raw);
    for repr in [GraphRepr::AdjacencyList, GraphRepr::AdjacencyMatrix] {
        let mut graph = Graph::new(repr);
        for node in order {
            graph.add_node(*node);
        }
        for &(left, right, weight) in raw {
            graph.add_edge(left, right, weight);
        }
        assert_eq!(
            graph.edges(),
            oracle,
            "repr={repr:?}, order={order:?}, raw={raw:?}"
        );
        // Enumeration must not rewrite the stored graph.
        assert_eq!(graph.edges(), oracle);
        for (left, right, weight) in &oracle {
            assert_eq!(graph.edge_weight(left, right), Ok(*weight));
        }
    }
}

#[test]
fn reversed_insertion_and_loop_have_canonical_endpoints() {
    check(
        &["d", "c", "b", "a"],
        &[("d", "a", 0.0), ("c", "b", 0.0), ("c", "c", 1.0)],
    );
}

#[test]
fn exhaustive_four_node_edge_subsets_match_raw_slice_model() {
    // Ten unordered pairs include the four diagonal loops. Each subset is
    // checked under two node histories, both storage layouts, and two weight
    // schedules (one makes every present edge tie).
    for mask in 0..(1_u16 << PAIRS.len()) {
        for all_tied in [false, true] {
            let raw: Vec<_> = PAIRS
                .iter()
                .enumerate()
                .filter(|(index, _)| mask & (1 << index) != 0)
                .map(|(index, &(left, right))| {
                    let weight = if all_tied { 0.0 } else { (index % 3) as f64 };
                    (NODES[right], NODES[left], weight)
                })
                .collect();
            check(&NODES, &raw);
            check(&["d", "b", "a", "c"], &raw);
        }
    }
}

#[test]
fn seeded_longer_histories_are_replayable() {
    // Fixed SplitMix64 state and iteration number make any failing history
    // reproducible. Repeated additions exercise last-write-wins semantics.
    let mut state = 0xED6E_2026_5EED_u64;
    for _iteration in 0..1024 {
        let mut raw = Vec::new();
        for _ in 0..48 {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            let left = (z & 3) as usize;
            let right = ((z >> 2) & 3) as usize;
            let weight = ((z >> 4) & 3) as f64;
            raw.push((NODES[left], NODES[right], weight));
        }
        // A failure prints the complete raw history for replay with this seed.
        check(&["d", "c", "b", "a"], &raw);
    }
}
