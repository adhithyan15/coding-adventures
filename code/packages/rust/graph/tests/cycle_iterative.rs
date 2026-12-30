use graph::{has_cycle, Graph, GraphRepr};
use std::collections::BTreeSet;
const NAMES: [&str; 5] = ["A", "B", "C", "D", "E"];
fn pairs() -> Vec<(usize, usize)> {
    (0..5)
        .flat_map(|a| ((a + 1)..5).map(move |b| (a, b)))
        .collect()
}
fn root(parent: &mut [usize], mut node: usize) -> usize {
    while parent[node] != node {
        node = parent[node];
    }
    node
}
/// Test-owned union-find oracle; never reads Graph or DFS state.
fn expected_cycle(nodes: usize, edges: &BTreeSet<(usize, usize)>) -> bool {
    let mut parent: Vec<usize> = (0..nodes).collect();
    for &(a, b) in edges {
        if a == b {
            return true;
        }
        let ra = root(&mut parent, a);
        let rb = root(&mut parent, b);
        if ra == rb {
            return true;
        }
        parent[ra] = rb;
    }
    false
}
fn accepts(nodes: usize, edges: &BTreeSet<(usize, usize)>, answer: bool) -> bool {
    answer == expected_cycle(nodes, edges)
}
fn representations() -> [GraphRepr; 2] {
    [GraphRepr::AdjacencyList, GraphRepr::AdjacencyMatrix]
}
#[test]
fn exhaustive_five_node_masks_match_union_find() {
    let pairs = pairs();
    for repr in representations() {
        for mask in 0..(1usize << pairs.len()) {
            let mut graph = Graph::new(repr);
            let mut edges = BTreeSet::new();
            for name in NAMES {
                graph.add_node(name);
            }
            for (bit, &(a, b)) in pairs.iter().enumerate() {
                if mask & (1 << bit) != 0 {
                    graph.add_edge(NAMES[a], NAMES[b], if bit % 2 == 0 { 0.0 } else { 2.0 });
                    edges.insert((a, b));
                }
            }
            assert!(
                accepts(5, &edges, has_cycle(&graph)),
                "repr={repr:?} mask={mask:#x}"
            );
        }
    }
}

#[test]
fn direct_loop_delete_readd_and_negative_controls() {
    for repr in representations() {
        let mut graph = Graph::new(repr);
        graph.add_node("isolate");
        graph.add_edge("A", "B", 0.0);
        graph.add_edge("B", "C", 1.0);
        let stale_path_answer = has_cycle(&graph);
        assert!(!stale_path_answer);
        graph.add_edge("A", "C", 5.0);
        let triangle = BTreeSet::from([(0, 1), (1, 2), (0, 2)]);
        assert!(!accepts(3, &triangle, stale_path_answer));
        assert!(has_cycle(&graph));
        graph.remove_edge("A", "C").unwrap();
        assert!(!has_cycle(&graph));
        graph.add_edge("C", "C", 0.0);
        assert!(has_cycle(&graph));
        graph.remove_edge("C", "C").unwrap();
        assert!(!has_cycle(&graph));
        graph.add_edge("A", "C", 5.0);
        assert!(has_cycle(&graph));
    }
    let path = BTreeSet::from([(0, 1), (1, 2)]);
    let triangle = BTreeSet::from([(0, 1), (1, 2), (0, 2)]);
    assert!(!accepts(3, &path, true)); // fabricated extra cycle
    assert!(!accepts(3, &triangle, false)); // skipped or stale cycle
}
fn next_byte(state: &mut u64) -> u8 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state >> 17) as u8
}

#[test]
fn replayable_byte_histories_match_union_find() {
    let choices: Vec<(usize, usize)> = (0..5).flat_map(|a| (a..5).map(move |b| (a, b))).collect();
    for repr in representations() {
        for seed in 0..256u64 {
            let mut state = seed + 0xD700_2026_0001;
            let mut graph = Graph::new(repr);
            let mut edges = BTreeSet::new();
            for name in NAMES {
                graph.add_node(name);
            }
            for step in 0..16 {
                let byte = next_byte(&mut state);
                let (a, b) = choices[usize::from(byte) % choices.len()];
                if edges.remove(&(a, b)) {
                    graph.remove_edge(NAMES[a], NAMES[b]).unwrap();
                } else {
                    edges.insert((a, b));
                    graph.add_edge(NAMES[a], NAMES[b], if byte & 1 == 0 { 0.0 } else { 5.0 });
                }
                assert!(
                    accepts(5, &edges, has_cycle(&graph)),
                    "repr={repr:?} seed={seed} step={step}"
                );
            }
        }
    }
}

#[test]
fn deep_list_chain_never_recurses() {
    let mut graph = Graph::new(GraphRepr::AdjacencyList);
    for node in 0..12_000 {
        graph.add_edge(node.to_string(), (node + 1).to_string(), 0.0);
    }
    assert!(!has_cycle(&graph));
    graph.add_edge("0", "12000", 0.0);
    assert!(has_cycle(&graph));
}
