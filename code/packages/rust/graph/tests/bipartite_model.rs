use std::collections::BTreeSet;

use graph::{is_bipartite, Graph, GraphRepr};

const LABELS: [&str; 5] = ["", "a", "b", "c", "d"];
const PAIRS: [(usize, usize); 10] = [
    (0, 1),
    (0, 2),
    (0, 3),
    (0, 4),
    (1, 2),
    (1, 3),
    (1, 4),
    (2, 3),
    (2, 4),
    (3, 4),
];

fn representations() -> [GraphRepr; 2] {
    [GraphRepr::AdjacencyList, GraphRepr::AdjacencyMatrix]
}

// This model owns edge membership independently of Graph's neighbor/storage
// methods. Brute-force every possible color assignment, rather than replaying
// the production queue. A loop rejects every assignment automatically.
#[derive(Clone, Debug)]
struct Model {
    nodes: [bool; 5],
    edges: BTreeSet<(usize, usize)>,
}

impl Model {
    fn empty() -> Self {
        Self {
            nodes: [false; 5],
            edges: BTreeSet::new(),
        }
    }

    fn add_edge(&mut self, left: usize, right: usize) {
        self.nodes[left] = true;
        self.nodes[right] = true;
        self.edges.insert((left.min(right), left.max(right)));
    }

    fn remove_edge(&mut self, left: usize, right: usize) {
        self.edges.remove(&(left.min(right), left.max(right)));
    }

    fn remove_node(&mut self, node: usize) {
        self.nodes[node] = false;
        self.edges
            .retain(|(left, right)| *left != node && *right != node);
    }

    fn expected(&self) -> bool {
        (0..(1usize << LABELS.len())).any(|bits| {
            self.edges
                .iter()
                .all(|(left, right)| ((bits >> left) & 1) != ((bits >> right) & 1))
        })
    }
}

fn accepts(model: &Model, observed: bool) -> bool {
    observed == model.expected()
}

#[test]
fn finite_five_node_color_assignment_oracle() {
    for repr in representations() {
        for reverse in [false, true] {
            for mask in 0..(1usize << PAIRS.len()) {
                let mut model = Model::empty();
                model.nodes.fill(true);
                let mut graph = Graph::new(repr);
                let mut order: Vec<_> = (0..LABELS.len()).collect();
                if reverse {
                    order.reverse();
                }
                for index in order {
                    graph.add_node(LABELS[index]);
                }
                for (bit, (left, right)) in PAIRS.iter().enumerate() {
                    if (mask >> bit) & 1 == 1 {
                        model.add_edge(*left, *right);
                        graph.add_edge(LABELS[*left], LABELS[*right], 0.0);
                    }
                }
                let nodes_before = graph.nodes();
                let edges_before = graph.edges();
                assert!(
                    accepts(&model, is_bipartite(&graph)),
                    "repr={repr:?} reverse={reverse} mask={mask}"
                );
                assert_eq!(graph.nodes(), nodes_before);
                assert_eq!(graph.edges(), edges_before);
            }
        }
    }
}

#[test]
fn direct_disconnected_loop_zero_and_remove_readd_cases() {
    for repr in representations() {
        let mut graph = Graph::new(repr);
        let mut model = Model::empty();
        assert!(accepts(&model, is_bipartite(&graph)));
        graph.add_node("");
        model.nodes[0] = true;
        graph.add_node("d");
        model.nodes[4] = true;
        assert!(accepts(&model, is_bipartite(&graph)));

        for (left, right) in [(1, 2), (2, 3), (3, 1)] {
            graph.add_edge(LABELS[left], LABELS[right], 0.0);
            model.add_edge(left, right);
        }
        assert!(!model.expected());
        assert!(accepts(&model, is_bipartite(&graph)));
        graph.remove_edge("c", "a").unwrap();
        model.remove_edge(3, 1);
        assert!(accepts(&model, is_bipartite(&graph)));
        graph.add_edge("c", "a", 0.0);
        model.add_edge(3, 1);
        assert!(accepts(&model, is_bipartite(&graph)));
        graph.remove_node("b").unwrap();
        model.remove_node(2);
        assert!(accepts(&model, is_bipartite(&graph)));
        graph.add_edge("a", "a", 0.0);
        model.add_edge(1, 1);
        assert!(accepts(&model, is_bipartite(&graph)));
    }
}

// A fixed LCG keeps a failure replayable from its seed and step. The byte
// corpus below uses this same independent model and predicate on a separate
// family of bounded action streams.
fn next(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *state
}

fn apply_action(model: &mut Model, graph: &mut Graph, action: u64) {
    let left = ((action >> 8) as usize) % LABELS.len();
    let right = ((action >> 16) as usize) % LABELS.len();
    match action % 4 {
        0 => {
            model.nodes[left] = true;
            graph.add_node(LABELS[left]);
        }
        1 => {
            model.add_edge(left, right);
            graph.add_edge(LABELS[left], LABELS[right], 0.0);
        }
        2 => {
            model.remove_edge(left, right);
            if graph.has_edge(LABELS[left], LABELS[right]) {
                graph.remove_edge(LABELS[left], LABELS[right]).unwrap();
            }
        }
        _ => {
            model.remove_node(left);
            if graph.has_node(LABELS[left]) {
                graph.remove_node(LABELS[left]).unwrap();
            }
        }
    }
}

#[test]
fn seeded_mutation_histories() {
    for repr in representations() {
        for seed in 0..128u64 {
            let mut state = seed ^ 0x9e3779b97f4a7c15;
            let mut model = Model::empty();
            let mut graph = Graph::new(repr);
            for step in 0..24 {
                apply_action(&mut model, &mut graph, next(&mut state));
                assert!(
                    accepts(&model, is_bipartite(&graph)),
                    "repr={repr:?} seed={seed} step={step} model={model:?}"
                );
            }
        }
    }
}

#[test]
fn byte_seed_corpus_with_replay_selector() {
    let filter = std::env::var("GRAPH_BIPARTITE_FUZZ_SEED")
        .ok()
        .map(|value| value.parse::<u8>().expect("seed must be 0..255"));
    for repr in representations() {
        for seed in 0..256u16 {
            if filter.is_some_and(|wanted| u16::from(wanted) != seed) {
                continue;
            }
            let mut model = Model::empty();
            let mut graph = Graph::new(repr);
            let mut state = u64::from(seed) ^ 0xd1b54a32d192ed03;
            for step in 0..16 {
                let byte = next(&mut state) as u8;
                let action = u64::from(byte)
                    | ((u64::from(byte >> 2) % 5) << 8)
                    | ((u64::from(byte >> 5) % 5) << 16);
                apply_action(&mut model, &mut graph, action);
                assert!(
                    accepts(&model, is_bipartite(&graph)),
                    "repr={repr:?} seed={seed} step={step} byte={byte} model={model:?}"
                );
            }
        }
    }
}

#[test]
fn fabricated_skipped_and_stale_results_fail_the_same_predicate() {
    let mut model = Model::empty();
    model.add_edge(1, 2);
    model.add_edge(2, 3);
    assert!(model.expected());
    model.add_edge(3, 1); // A completed writer closes the odd cycle.
    assert!(!model.expected());
    assert!(!accepts(&model, true)); // skipped cycle or stale pre-write read
    assert!(accepts(&model, false));
    model.remove_edge(3, 1);
    assert!(!accepts(&model, false)); // fabricated extra cycle
}

#[test]
fn twelve_thousand_node_list_path_uses_bounded_stack() {
    let mut graph = Graph::new(GraphRepr::AdjacencyList);
    for index in 0..11_999 {
        graph.add_edge(index.to_string(), (index + 1).to_string(), 0.0);
    }
    assert!(is_bipartite(&graph));
    graph.add_edge("0", "2", 0.0);
    assert!(!is_bipartite(&graph));
}
