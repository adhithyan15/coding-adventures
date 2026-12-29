//! Bounded, replayable histories checked against a separate graph state model.
//!
//! This checker does not use `Graph` to predict an operation. It only uses a
//! final detached snapshot as an observed result, then searches the at-most
//! 4! sequential schedules allowed by real-time precedence.

use graph::{ConcurrentGraph, ConcurrentGraphError, GraphError, GraphRepr, WeightedEdge};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Barrier};
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
enum Op {
    AddNode(&'static str),
    AddEdge(&'static str, &'static str, f64),
    RemoveEdge(&'static str, &'static str),
    HasNode(&'static str),
    HasEdge(&'static str, &'static str),
    Snapshot,
}

#[derive(Clone, Debug, PartialEq)]
enum Seen {
    Unit,
    Bool(bool),
    GraphError(GraphError),
    Snapshot(Vec<String>, Vec<WeightedEdge>),
}

#[derive(Clone, Debug)]
struct Record {
    operation: Op,
    invoked: usize,
    responded: usize,
    seen: Seen,
}

fn canonical(left: &str, right: &str) -> (String, String) {
    if left <= right {
        (left.into(), right.into())
    } else {
        (right.into(), left.into())
    }
}

fn normalized(mut edges: Vec<WeightedEdge>) -> Vec<WeightedEdge> {
    for (left, right, _) in &mut edges {
        if left > right {
            std::mem::swap(left, right);
        }
    }
    edges.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.total_cmp(&b.2)));
    edges
}

fn performed(owner: &ConcurrentGraph, op: Op) -> Seen {
    match op {
        Op::AddNode(node) => {
            owner.add_node(node).unwrap();
            Seen::Unit
        }
        Op::AddEdge(left, right, weight) => {
            owner.add_edge(left, right, weight).unwrap();
            Seen::Unit
        }
        Op::RemoveEdge(left, right) => match owner.remove_edge(left, right) {
            Ok(()) => Seen::Unit,
            Err(ConcurrentGraphError::Graph(error)) => Seen::GraphError(error),
            Err(other) => panic!("unexpected owner error: {other}"),
        },
        Op::HasNode(node) => Seen::Bool(owner.has_node(node).unwrap()),
        Op::HasEdge(left, right) => Seen::Bool(owner.has_edge(left, right).unwrap()),
        Op::Snapshot => {
            let graph = owner.snapshot().unwrap();
            Seen::Snapshot(graph.nodes(), normalized(graph.edges()))
        }
    }
}

#[derive(Clone, Default)]
struct Model {
    nodes: BTreeSet<String>,
    edges: BTreeMap<(String, String), f64>,
}

impl Model {
    fn edges(&self) -> Vec<WeightedEdge> {
        self.edges
            .iter()
            .map(|((left, right), weight)| (left.clone(), right.clone(), *weight))
            .collect()
    }

    fn apply(&mut self, op: Op) -> Seen {
        match op {
            Op::AddNode(node) => {
                self.nodes.insert(node.into());
                Seen::Unit
            }
            Op::AddEdge(left, right, weight) => {
                self.nodes.insert(left.into());
                self.nodes.insert(right.into());
                self.edges.insert(canonical(left, right), weight);
                Seen::Unit
            }
            Op::RemoveEdge(left, right) => {
                if self.edges.remove(&canonical(left, right)).is_some() {
                    Seen::Unit
                } else {
                    Seen::GraphError(GraphError::EdgeNotFound(left.into(), right.into()))
                }
            }
            Op::HasNode(node) => Seen::Bool(self.nodes.contains(node)),
            Op::HasEdge(left, right) => {
                Seen::Bool(self.edges.contains_key(&canonical(left, right)))
            }
            Op::Snapshot => Seen::Snapshot(self.nodes.iter().cloned().collect(), self.edges()),
        }
    }
}

fn accepts(records: &[Record], final_nodes: &[String], final_edges: &[WeightedEdge]) -> bool {
    fn visit(
        records: &[Record],
        used: u8,
        model: Model,
        final_nodes: &[String],
        final_edges: &[WeightedEdge],
    ) -> bool {
        if used.count_ones() as usize == records.len() {
            return model.nodes.iter().cloned().collect::<Vec<_>>() == final_nodes
                && model.edges() == final_edges;
        }
        for (index, record) in records.iter().enumerate() {
            let bit = 1u8 << index;
            if used & bit != 0 {
                continue;
            }
            // A response that preceded this invocation must already have
            // been placed in the sequential order.
            if records.iter().enumerate().any(|(other_index, other)| {
                used & (1u8 << other_index) == 0
                    && other_index != index
                    && other.responded < record.invoked
            }) {
                continue;
            }
            let mut next = model.clone();
            if next.apply(record.operation) != record.seen {
                continue;
            }
            if visit(records, used | bit, next, final_nodes, final_edges) {
                return true;
            }
        }
        false
    }
    assert!(records.len() <= 4, "checker is intentionally bounded");
    visit(records, 0, Model::default(), final_nodes, final_edges)
}

fn run_history(repr: GraphRepr, ops: [Op; 4], seed: u32) {
    let owner = ConcurrentGraph::new(repr);
    let barrier = Arc::new(Barrier::new(ops.len() + 1));
    let clock = Arc::new(AtomicUsize::new(1));
    let (sender, receiver) = mpsc::channel();
    let mut workers = Vec::new();
    for op in ops {
        let owner = owner.clone();
        let barrier = barrier.clone();
        let clock = clock.clone();
        let sender = sender.clone();
        workers.push(thread::spawn(move || {
            let invoked = clock.fetch_add(1, Ordering::SeqCst);
            barrier.wait();
            let seen = performed(&owner, op);
            let responded = clock.fetch_add(1, Ordering::SeqCst);
            sender
                .send(Record {
                    operation: op,
                    invoked,
                    responded,
                    seen,
                })
                .unwrap();
        }));
    }
    drop(sender);
    barrier.wait();
    let records: Vec<Record> = (0..ops.len())
        .map(|_| {
            receiver
                .recv_timeout(Duration::from_secs(3))
                .expect("history worker timeout")
        })
        .collect();
    for worker in workers {
        worker.join().expect("history worker panic");
    }
    let final_graph = owner.snapshot().unwrap();
    let final_nodes = final_graph.nodes();
    let final_edges = normalized(final_graph.edges());
    assert!(accepts(&records, &final_nodes, &final_edges),
        "non-linearizable bounded history repr={repr:?} seed={seed} records={records:?} final={final_nodes:?}/{final_edges:?}");
}

fn operations_from_seed(mut seed: u32) -> [Op; 4] {
    if seed == 0 {
        seed = 0x9e37_79b9;
    }
    std::array::from_fn(|_| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let names = ["A", "B", "C"];
        let left = names[(seed as usize) % 3];
        let right = names[((seed >> 8) as usize) % 3];
        match (seed >> 16) % 6 {
            0 => Op::AddNode(left),
            1 => Op::AddEdge(left, right, f64::from((seed >> 24) % 3)),
            2 => Op::RemoveEdge(left, right),
            3 => Op::HasNode(left),
            4 => Op::HasEdge(left, right),
            _ => Op::Snapshot,
        }
    })
}

#[test]
fn fixed_and_byte_seeded_histories_match_independent_model() {
    for repr in [GraphRepr::AdjacencyList, GraphRepr::AdjacencyMatrix] {
        for seed in [1701, 8831, 20261204, 0xc0ffee, 91771] {
            run_history(repr, operations_from_seed(seed), seed);
        }
        // The byte-sized corpus makes every failure replayable by its seed.
        for seed in 0..=255 {
            run_history(repr, operations_from_seed(seed), seed);
        }
    }
}

#[test]
fn real_time_precedence_and_impossible_history_are_enforced() {
    let owner = ConcurrentGraph::new(GraphRepr::AdjacencyList);
    let clock = Arc::new(AtomicUsize::new(1));
    let (sender, receiver) = mpsc::channel();

    let first_owner = owner.clone();
    let first_clock = clock.clone();
    let first_sender = sender.clone();
    let first = thread::spawn(move || {
        let invoked = first_clock.fetch_add(1, Ordering::SeqCst);
        let seen = performed(&first_owner, Op::AddNode("A"));
        let responded = first_clock.fetch_add(1, Ordering::SeqCst);
        first_sender
            .send(Record {
                operation: Op::AddNode("A"),
                invoked,
                responded,
                seen,
            })
            .unwrap();
    });
    let first_record = receiver
        .recv_timeout(Duration::from_secs(3))
        .expect("first worker timeout");
    first.join().expect("first worker panic");

    // The second OS thread is not spawned until the first response has been
    // observed. This is a real response-before-invocation precedence edge.
    let second_owner = owner.clone();
    let second_clock = clock.clone();
    let second_sender = sender.clone();
    let second = thread::spawn(move || {
        let invoked = second_clock.fetch_add(1, Ordering::SeqCst);
        let seen = performed(&second_owner, Op::HasNode("A"));
        let responded = second_clock.fetch_add(1, Ordering::SeqCst);
        second_sender
            .send(Record {
                operation: Op::HasNode("A"),
                invoked,
                responded,
                seen,
            })
            .unwrap();
    });
    let second_record = receiver
        .recv_timeout(Duration::from_secs(3))
        .expect("second worker timeout");
    second.join().expect("second worker panic");
    assert!(first_record.responded < second_record.invoked);
    let records = vec![first_record, second_record];
    assert!(accepts(&records, &["A".into()], &[]));
    let mut impossible = records;
    impossible[1].seen = Seen::Bool(false);
    assert!(!accepts(&impossible, &["A".into()], &[]));
    assert!(!accepts(
        &[Record {
            operation: Op::HasNode("missing"),
            invoked: 1,
            responded: 2,
            seen: Seen::Bool(true)
        }],
        &[],
        &[]
    ));
}
