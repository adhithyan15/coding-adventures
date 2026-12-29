//! Independent ordered-adjacency oracle for detached concurrent traversals.
use graph::{bfs, dfs, ConcurrentGraph, ConcurrentGraphError, GraphError, GraphRepr};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Barrier};
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug)]
struct Adj(BTreeMap<String, BTreeSet<String>>);

impl Adj {
    fn new() -> Self {
        Self(BTreeMap::new())
    }
    fn add_node(&mut self, node: &str) {
        self.0.entry(node.into()).or_default();
    }
    fn add_edge(&mut self, left: &str, right: &str) {
        self.add_node(left);
        self.add_node(right);
        self.0.get_mut(left).unwrap().insert(right.into());
        self.0.get_mut(right).unwrap().insert(left.into());
    }
    fn remove_edge(&mut self, left: &str, right: &str) {
        if let Some(neighbors) = self.0.get_mut(left) {
            neighbors.remove(right);
        }
        if let Some(neighbors) = self.0.get_mut(right) {
            neighbors.remove(left);
        }
    }
    fn remove_node(&mut self, node: &str) {
        self.0.remove(node);
        for neighbors in self.0.values_mut() {
            neighbors.remove(node);
        }
    }
    fn bfs(&self, start: &str) -> Result<Vec<String>, ConcurrentGraphError> {
        if !self.0.contains_key(start) {
            return Err(missing(start));
        }
        let mut seen = BTreeSet::from([start.to_string()]);
        let mut queue = VecDeque::from([start.to_string()]);
        let mut out = Vec::new();
        while let Some(node) = queue.pop_front() {
            out.push(node.clone());
            for neighbor in &self.0[&node] {
                if seen.insert(neighbor.clone()) {
                    queue.push_back(neighbor.clone());
                }
            }
        }
        Ok(out)
    }
    fn dfs(&self, start: &str) -> Result<Vec<String>, ConcurrentGraphError> {
        if !self.0.contains_key(start) {
            return Err(missing(start));
        }
        let mut seen = BTreeSet::new();
        let mut stack = vec![start.to_string()];
        let mut out = Vec::new();
        while let Some(node) = stack.pop() {
            if !seen.insert(node.clone()) {
                continue;
            }
            out.push(node.clone());
            for neighbor in self.0[&node].iter().rev() {
                if !seen.contains(neighbor) {
                    stack.push(neighbor.clone());
                }
            }
        }
        Ok(out)
    }
    fn edges(&self) -> BTreeSet<(String, String)> {
        let mut out = BTreeSet::new();
        for (node, neighbors) in &self.0 {
            for neighbor in neighbors {
                if node <= neighbor {
                    out.insert((node.clone(), neighbor.clone()));
                }
            }
        }
        out
    }
}

fn missing(start: &str) -> ConcurrentGraphError {
    ConcurrentGraphError::Graph(GraphError::NodeNotFound(start.into()))
}

fn check(owner: &ConcurrentGraph, model: &Adj, starts: &[&str], context: &str) {
    for start in starts {
        assert_eq!(
            owner.bfs_snapshot(start),
            model.bfs(start),
            "BFS {start:?} {context}"
        );
        assert_eq!(
            owner.dfs_snapshot(start),
            model.dfs(start),
            "DFS {start:?} {context}"
        );
    }
}

#[test]
fn finite_order_and_detachment_match_independent_model() {
    let names = ["", "A\0B", "é"];
    let pairs = [(0, 0), (0, 1), (0, 2), (1, 1), (1, 2), (2, 2)];
    for repr in [GraphRepr::AdjacencyList, GraphRepr::AdjacencyMatrix] {
        for mask in 0..64u8 {
            let owner = ConcurrentGraph::new(repr);
            let mut model = Adj::new();
            for node in names.into_iter().rev() {
                owner.add_node(node).unwrap();
                model.add_node(node);
            }
            for (index, (a, b)) in pairs.iter().enumerate() {
                if mask & (1 << index) != 0 {
                    owner.add_edge(names[*a], names[*b], 0.0).unwrap();
                    model.add_edge(names[*a], names[*b]);
                }
            }
            check(
                &owner,
                &model,
                &["", "A\0B", "é", "missing"],
                &format!("repr={repr:?} mask={mask}"),
            );
            let old = owner.snapshot().unwrap();
            let old_bfs = bfs(&old, "").unwrap();
            let old_dfs = dfs(&old, "").unwrap();
            assert_eq!(old_bfs, model.bfs("").unwrap());
            assert_eq!(old_dfs, model.dfs("").unwrap());
            owner.add_node("Z").unwrap();
            owner.add_edge("", "Z", 1.0).unwrap();
            model.add_edge("", "Z");
            assert_eq!(bfs(&old, "").unwrap(), old_bfs);
            assert_eq!(dfs(&old, "").unwrap(), old_dfs);
            check(
                &owner,
                &model,
                &["", "Z"],
                &format!("repr={repr:?} mask={mask} after write"),
            );
            let mut detached = owner.bfs_snapshot("").unwrap();
            detached.clear();
            assert_eq!(owner.bfs_snapshot(""), model.bfs(""));
        }
    }
}

fn next(seed: &mut u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed
}

fn run_replay(repr: GraphRepr, original: u32, steps: usize) {
    let names = ["A", "B", "C"];
    let owner = ConcurrentGraph::new(repr);
    let mut model = Adj::new();
    let mut seed = original.wrapping_add(1);
    for step in 0..steps {
        let bits = next(&mut seed);
        let left = names[bits as usize % 3];
        let right = names[(bits >> 8) as usize % 3];
        match (bits >> 16) % 4 {
            0 => {
                owner.add_node(left).unwrap();
                model.add_node(left);
            }
            1 => {
                owner.add_edge(left, right, 0.0).unwrap();
                model.add_edge(left, right);
            }
            2 => {
                if model.edges().contains(&ordered(left, right)) {
                    owner.remove_edge(left, right).unwrap();
                    model.remove_edge(left, right);
                }
            }
            _ => {
                if model.0.contains_key(left) {
                    owner.remove_node(left).unwrap();
                    model.remove_node(left);
                }
            }
        }
        check(
            &owner,
            &model,
            &["A", "B", "C", "missing"],
            &format!("repr={repr:?} seed={original} step={step}"),
        );
    }
}

#[test]
fn replayable_action_histories_match_independent_model() {
    for repr in [GraphRepr::AdjacencyList, GraphRepr::AdjacencyMatrix] {
        for seed in 0..64u32 {
            run_replay(repr, seed, 64);
        }
    }
}

/// The explicit byte-seed corpus is a bounded, replayable fuzz lane.
#[test]
fn bounded_byte_seed_traversal_fuzz() {
    for repr in [GraphRepr::AdjacencyList, GraphRepr::AdjacencyMatrix] {
        for seed in 0..=255u32 {
            run_replay(repr, seed, 16);
        }
    }
}

#[test]
fn retained_snapshot_survives_distinct_concurrent_writer() {
    for repr in [GraphRepr::AdjacencyList, GraphRepr::AdjacencyMatrix] {
        let owner = ConcurrentGraph::new(repr);
        owner.add_edge("A", "B", 0.0).unwrap();
        owner.add_node("C").unwrap();
        let retained = owner.snapshot().unwrap();
        let mut before = Adj::new();
        before.add_edge("A", "B");
        before.add_node("C");
        let ready = Arc::new(Barrier::new(2));
        let start = Arc::new(Barrier::new(2));
        let writer_owner = owner.clone();
        let writer_ready = ready.clone();
        let writer_start = start.clone();
        let writer = thread::spawn(move || {
            writer_ready.wait();
            writer_start.wait();
            writer_owner.add_edge("B", "C", 0.0).unwrap();
        });
        ready.wait();
        start.wait();
        for _ in 0..128 {
            assert_eq!(bfs(&retained, "A").unwrap(), before.bfs("A").unwrap());
            assert_eq!(dfs(&retained, "A").unwrap(), before.dfs("A").unwrap());
            thread::yield_now();
        }
        writer.join().unwrap();
        assert_eq!(bfs(&retained, "A").unwrap(), before.bfs("A").unwrap());
        before.add_edge("B", "C");
        check(
            &owner,
            &before,
            &["A", "C"],
            &format!("post-writer {repr:?}"),
        );
    }
}

fn ordered(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.into(), b.into())
    } else {
        (b.into(), a.into())
    }
}

#[derive(Clone, Copy, Debug)]
enum Op {
    AddBC,
    RemoveAB,
    BfsA,
    DfsA,
}
#[derive(Clone, Debug, PartialEq)]
enum Seen {
    Unit,
    Walk(Result<Vec<String>, ConcurrentGraphError>),
}
#[derive(Clone, Debug)]
struct Record {
    op: Op,
    invoked: usize,
    responded: usize,
    seen: Seen,
}
fn performed(owner: &ConcurrentGraph, op: Op) -> Seen {
    match op {
        Op::AddBC => {
            owner.add_edge("B", "C", 0.0).unwrap();
            Seen::Unit
        }
        Op::RemoveAB => {
            owner.remove_edge("A", "B").unwrap();
            Seen::Unit
        }
        Op::BfsA => Seen::Walk(owner.bfs_snapshot("A")),
        Op::DfsA => Seen::Walk(owner.dfs_snapshot("A")),
    }
}
fn modeled(model: &mut Adj, op: Op) -> Seen {
    match op {
        Op::AddBC => {
            model.add_edge("B", "C");
            Seen::Unit
        }
        Op::RemoveAB => {
            model.remove_edge("A", "B");
            Seen::Unit
        }
        Op::BfsA => Seen::Walk(model.bfs("A")),
        Op::DfsA => Seen::Walk(model.dfs("A")),
    }
}
fn accepts(records: &[Record], final_edges: &BTreeSet<(String, String)>) -> bool {
    fn search(
        records: &[Record],
        used: u8,
        model: Adj,
        final_edges: &BTreeSet<(String, String)>,
    ) -> bool {
        if used.count_ones() as usize == records.len() {
            return &model.edges() == final_edges;
        }
        for (i, record) in records.iter().enumerate() {
            let bit = 1 << i;
            if used & bit != 0 {
                continue;
            }
            if records.iter().enumerate().any(|(j, before)| {
                j != i && used & (1 << j) == 0 && before.responded < record.invoked
            }) {
                continue;
            }
            let mut next = model.clone();
            if modeled(&mut next, record.op) == record.seen
                && search(records, used | bit, next, final_edges)
            {
                return true;
            }
        }
        false
    }
    assert!(records.len() <= 4);
    let mut initial = Adj::new();
    for node in ["A", "B", "C"] {
        initial.add_node(node);
    }
    initial.add_edge("A", "B");
    search(records, 0, initial, final_edges)
}
fn actual_edges(owner: &ConcurrentGraph) -> BTreeSet<(String, String)> {
    owner
        .edges()
        .unwrap()
        .into_iter()
        .map(|(a, b, _)| ordered(&a, &b))
        .collect()
}

#[test]
fn mixed_real_time_histories_and_executed_stale_negatives() {
    let ops = [Op::AddBC, Op::RemoveAB, Op::BfsA, Op::DfsA];
    for repr in [GraphRepr::AdjacencyList, GraphRepr::AdjacencyMatrix] {
        for seed in 0..32u32 {
            let owner = ConcurrentGraph::new(repr);
            for node in ["A", "B", "C"] {
                owner.add_node(node).unwrap();
            }
            owner.add_edge("A", "B", 1.0).unwrap();
            let ready = Arc::new(Barrier::new(ops.len() + 1));
            let start = Arc::new(Barrier::new(ops.len() + 1));
            let clock = Arc::new(AtomicUsize::new(1));
            let (send, recv) = mpsc::channel();
            let mut workers = Vec::new();
            for (index, op) in ops.into_iter().enumerate() {
                let owner = owner.clone();
                let ready = ready.clone();
                let start = start.clone();
                let clock = clock.clone();
                let send = send.clone();
                workers.push(thread::spawn(move || {
                    ready.wait();
                    start.wait();
                    if (seed as usize + index) % 4 == 0 {
                        thread::yield_now();
                    }
                    let invoked = clock.fetch_add(1, Ordering::SeqCst);
                    let seen = performed(&owner, op);
                    let responded = clock.fetch_add(1, Ordering::SeqCst);
                    send.send(Record {
                        op,
                        invoked,
                        responded,
                        seen,
                    })
                    .unwrap();
                }));
            }
            drop(send);
            ready.wait();
            start.wait();
            let records: Vec<_> = (0..ops.len())
                .map(|_| recv.recv_timeout(Duration::from_secs(3)).unwrap())
                .collect();
            for worker in workers {
                worker.join().unwrap();
            }
            assert!(
                accepts(&records, &actual_edges(&owner)),
                "repr={repr:?} seed={seed} {records:?}"
            );
        }
        let owner = ConcurrentGraph::new(repr);
        for node in ["A", "B", "C"] {
            owner.add_node(node).unwrap();
        }
        owner.add_edge("A", "B", 1.0).unwrap();
        let clock = Arc::new(AtomicUsize::new(1));
        let (send, recv) = mpsc::channel();
        let writer_owner = owner.clone();
        let writer_clock = clock.clone();
        let writer_send = send.clone();
        let writer = thread::spawn(move || {
            let invoked = writer_clock.fetch_add(1, Ordering::SeqCst);
            let seen = performed(&writer_owner, Op::AddBC);
            let responded = writer_clock.fetch_add(1, Ordering::SeqCst);
            writer_send
                .send(Record {
                    op: Op::AddBC,
                    invoked,
                    responded,
                    seen,
                })
                .unwrap();
        });
        let first = recv.recv_timeout(Duration::from_secs(3)).unwrap();
        writer.join().unwrap();
        let read_owner = owner.clone();
        let read_clock = clock.clone();
        let read_send = send.clone();
        let reader = thread::spawn(move || {
            let invoked = read_clock.fetch_add(1, Ordering::SeqCst);
            let seen = performed(&read_owner, Op::BfsA);
            let responded = read_clock.fetch_add(1, Ordering::SeqCst);
            read_send
                .send(Record {
                    op: Op::BfsA,
                    invoked,
                    responded,
                    seen,
                })
                .unwrap();
        });
        let second = recv.recv_timeout(Duration::from_secs(3)).unwrap();
        reader.join().unwrap();
        assert!(first.responded < second.invoked);
        let records = vec![first, second];
        let final_edges = actual_edges(&owner);
        assert!(accepts(&records, &final_edges));
        let mut stale = records.clone();
        stale[1].seen = Seen::Walk(Ok(vec!["A".into(), "B".into()]));
        assert!(!accepts(&stale, &final_edges));
        let mut skipped = records;
        skipped[1].seen = Seen::Walk(Ok(vec!["A".into()]));
        assert!(!accepts(&skipped, &final_edges));
    }
}
