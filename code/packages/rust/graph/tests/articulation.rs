use std::collections::BTreeSet;

use graph::{articulation_points, Graph, GraphRepr};

type Edge = (String, String);

#[derive(Clone, Default)]
struct Model {
    nodes: BTreeSet<String>,
    edges: BTreeSet<Edge>,
}

fn edge(left: &str, right: &str) -> Edge {
    if left <= right {
        (left.into(), right.into())
    } else {
        (right.into(), left.into())
    }
}

impl Model {
    fn components_without(&self, removed: Option<&str>) -> usize {
        let mut unseen = self.nodes.clone();
        if let Some(removed) = removed {
            unseen.remove(removed);
        }
        let mut components = 0;
        while let Some(root) = unseen.iter().next().cloned() {
            components += 1;
            unseen.remove(&root);
            let mut pending = vec![root];
            while let Some(node) = pending.pop() {
                for (left, right) in &self.edges {
                    if removed == Some(left.as_str()) || removed == Some(right.as_str()) {
                        continue;
                    }
                    let neighbor = if left == &node {
                        Some(right)
                    } else if right == &node {
                        Some(left)
                    } else {
                        None
                    };
                    if let Some(neighbor) = neighbor {
                        if unseen.remove(neighbor) {
                            pending.push(neighbor.clone());
                        }
                    }
                }
            }
        }
        components
    }

    fn expected(&self) -> BTreeSet<String> {
        let before = self.components_without(None);
        self.nodes
            .iter()
            .filter(|candidate| self.components_without(Some(candidate.as_str())) > before)
            .cloned()
            .collect()
    }

    fn accepts(&self, observed: &BTreeSet<String>) -> bool {
        *observed == self.expected()
    }

    fn graph(&self, repr: GraphRepr, reverse: bool) -> Graph {
        let mut graph = Graph::new(repr);
        let mut nodes: Vec<_> = self.nodes.iter().collect();
        if reverse {
            nodes.reverse();
        }
        for node in nodes {
            graph.add_node(node.clone());
        }
        let mut edges: Vec<_> = self.edges.iter().collect();
        if reverse {
            edges.reverse();
        }
        for (left, right) in edges {
            graph.add_edge(left.clone(), right.clone(), 0.0);
        }
        graph
    }
}

fn reprs() -> [GraphRepr; 2] {
    [GraphRepr::AdjacencyList, GraphRepr::AdjacencyMatrix]
}

fn check(model: &Model, repr: GraphRepr, reverse: bool, context: &str) {
    let graph = model.graph(repr, reverse);
    let nodes = graph.nodes();
    let edges = graph.edges();
    let actual = articulation_points(&graph);
    assert!(model.accepts(&actual), "{context}: {repr:?}: {actual:?}");
    assert_eq!(graph.nodes(), nodes, "{context}: nodes changed");
    assert_eq!(graph.edges(), edges, "{context}: edges changed");
}

#[test]
fn finite_five_node_edges_and_registration_orders() {
    let labels = ["A", "B", "C", "D", "E"];
    let possible: Vec<_> = (0..5)
        .flat_map(|left| ((left + 1)..5).map(move |right| edge(labels[left], labels[right])))
        .collect();
    assert_eq!(possible.len(), 10);
    for mask in 0..(1 << possible.len()) {
        let mut model = Model::default();
        model.nodes.extend(labels.into_iter().map(String::from));
        for (bit, candidate) in possible.iter().enumerate() {
            if mask & (1 << bit) != 0 {
                model.edges.insert(candidate.clone());
            }
        }
        for repr in reprs() {
            for reverse in [false, true] {
                check(&model, repr, reverse, &format!("mask={mask}"));
            }
        }
    }
}

#[test]
fn direct_presence_loops_disconnected_and_deletion() {
    let mut model = Model::default();
    for repr in reprs() {
        check(&model, repr, false, "empty");
    }
    model.nodes.extend(["", "孤", "C", "D"].map(String::from));
    model.edges.insert(edge("", "孤"));
    model.edges.insert(edge("孤", "C"));
    model.edges.insert(edge("C", ""));
    model.edges.insert(edge("D", "D"));
    for repr in reprs() {
        check(&model, repr, false, "cycle and isolated loop");
    }
    model.edges.remove(&edge("C", ""));
    for repr in reprs() {
        check(&model, repr, false, "deleted cycle edge");
    }
    model.edges.insert(edge("C", ""));
    model.nodes.remove("孤");
    model.edges.retain(|(a, b)| a != "孤" && b != "孤");
    for repr in reprs() {
        check(&model, repr, false, "removed node");
    }
    model.nodes.insert("孤".into());
    model.edges.insert(edge("", "孤"));
    for repr in reprs() {
        check(&model, repr, false, "readded node");
    }
}

fn step(model: &mut Model, action: u8) {
    let labels = ["A", "B", "C", "D", "E"];
    let a = labels[(action as usize / 7) % 5];
    let b = labels[(action as usize / 31) % 5];
    match action % 4 {
        0 => {
            model.nodes.insert(a.into());
        }
        1 => {
            model.nodes.insert(a.into());
            model.nodes.insert(b.into());
            model.edges.insert(edge(a, b));
        }
        2 => {
            model.edges.remove(&edge(a, b));
        }
        _ => {
            model.nodes.remove(a);
            model.edges.retain(|(left, right)| left != a && right != a);
        }
    }
}

fn replay(seed: u8, steps: usize, repr: GraphRepr) {
    let mut model = Model::default();
    let mut state = (seed as u32) + 1;
    for index in 0..steps {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        step(&mut model, (state >> 16) as u8);
        check(
            &model,
            repr,
            index % 2 == 0,
            &format!("seed={seed} step={index}"),
        );
    }
}

#[test]
fn deterministic_mutation_replay() {
    let selected = std::env::var("RUST_ARTICULATION_SEED").ok().map(|raw| {
        raw.parse::<u8>()
            .expect("RUST_ARTICULATION_SEED must be 0..255")
    });
    for seed in 0..128u8 {
        if selected.is_some_and(|only| only != seed) {
            continue;
        }
        for repr in reprs() {
            replay(seed, 24, repr);
        }
    }
}

#[test]
fn byte_corpus_persists_each_history() {
    let selected = std::env::var("RUST_ARTICULATION_BYTE_SEED")
        .ok()
        .map(|raw| {
            raw.parse::<u8>()
                .expect("RUST_ARTICULATION_BYTE_SEED must be 0..255")
        });
    for seed in 0..=255u8 {
        if selected.is_some_and(|only| only != seed) {
            continue;
        }
        let mut bytes = [0u8; 16];
        let mut state = u32::from(seed) + 7;
        for byte in &mut bytes {
            state = state.wrapping_mul(2_265_709_541).wrapping_add(1);
            *byte = (state >> 17) as u8;
        }
        for repr in reprs() {
            let mut model = Model::default();
            for (index, byte) in bytes.into_iter().enumerate() {
                step(&mut model, byte);
                check(
                    &model,
                    repr,
                    false,
                    &format!("byte_seed={seed} step={index}"),
                );
            }
        }
    }
}

#[test]
fn fabricated_skipped_extra_and_stale_fail_same_predicate() {
    let mut model = Model::default();
    model.nodes.extend(["A", "B", "C"].map(String::from));
    model.edges.extend([edge("A", "B"), edge("B", "C")]);
    let expected = model.expected();
    assert_eq!(expected, BTreeSet::from(["B".to_string()]));
    assert!(model.accepts(&expected));
    let skipped = BTreeSet::new();
    assert!(!model.accepts(&skipped));
    let extra = BTreeSet::from(["A".to_string(), "B".to_string()]);
    assert!(!model.accepts(&extra));

    let stale = expected;
    model.edges.insert(edge("A", "C"));
    assert!(!model.accepts(&stale));
}

#[test]
fn twelve_thousand_node_list_chain() {
    let mut graph = Graph::new(GraphRepr::AdjacencyList);
    for index in 0..11_999 {
        graph.add_edge(index.to_string(), (index + 1).to_string(), 0.0);
    }
    let actual = articulation_points(&graph);
    assert_eq!(actual.len(), 11_998);
    assert!(!actual.contains("0"));
    assert!(!actual.contains("11999"));
    for index in 1..11_999 {
        assert!(actual.contains(&index.to_string()));
    }
}
