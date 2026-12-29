# DT00W: Rust ConcurrentGraph snapshot traversal reads

## Source and release boundary

This opt-in extension is based on the independently verified
`warehouse/rust-concurrent-graph-current-main@7a1c9c46dea5a64545120ab5289bfb853b7e8e7f`.
At selection, `main@12beaec34135981f9abe75526a0cd84ce8edea12` has byte-identical
ordinary `graph.rs` (`b3165410`) and `algorithms.rs` (`e9ee4ef3`); the owner
`concurrent.rs` is `5c50d8e9`. No sequential Graph or ordinary algorithm
behavior changes. This stacked branch is warehouse-only until its predecessor
merges and a fresh release restack passes.

## API and atomicity

Add inherent methods to `ConcurrentGraph`:

```rust
pub fn bfs_snapshot(&self, start: &str) -> Result<Vec<String>, ConcurrentGraphError>;
pub fn dfs_snapshot(&self, start: &str) -> Result<Vec<String>, ConcurrentGraphError>;
```

Each method calls `self.snapshot()` exactly once, deep-cloning the complete
Graph under one read lock. It releases the guard before invoking unchanged
`algorithms::bfs` or `algorithms::dfs` on the detached clone. Traversal
therefore observes one owner state. It may overlap a later writer without
holding that writer's lock while it walks the clone. The methods return owned
vectors; callers may mutate them without changing the owner. Do not implement
`TraversalGraph` for the live `ConcurrentGraph`, since per-neighbor lock
acquisition would combine different owner revisions. No caller callback runs
under the lock.

The ordinary algorithms determine traversal order: their neighbor lists are
lexically sorted by `Graph`, BFS queues them in that order, and DFS reverses
the list before stack insertion. Both representations must produce the same
order for the same graph, including empty-string, NUL-containing and
non-ASCII labels. An isolated existing start returns `[start]`; a disconnected
component excludes unreachable nodes; a self-loop does not repeat a node.
Missing start returns
`ConcurrentGraphError::Graph(GraphError::NodeNotFound(start.to_string()))`,
including the ordinary message. Poisoning the owner read lock returns
`ConcurrentGraphError::Poisoned` before traversal. The snapshot clone costs
O(V+E+P) space and time for nodes, edges and property bags; traversal adds
O(V+E) time and O(V) transient state over the reachable subgraph. These are
asymptotic accounts, not measured hardware effects.

## Verification contract

- Direct unit tests compare both methods to ordinary BFS/DFS on a pre-call
  detached snapshot for both representations. Cover empty graph/missing start,
  isolated start, diamond and disconnected graphs, self-loop, deletion and
  re-addition, label ordering ties and detached result vectors.
- An independent ordered-adjacency model must derive BFS queue order and DFS
  reverse-push order without invoking `Graph::neighbors` or ordinary
  algorithms. Exhaustively enumerate a small finite edge-state space, then
  run deterministic seeded action histories and a replayable fuzz target.
  Feed positive outcomes and fabricated skipped/stale traversal outcomes to
  the same acceptance predicate.
- Bounded real-thread writer/traversal histories use a ready barrier, record
  invocation and response order, and search finite sequential histories
  respecting response-before-invocation edges. An executed negative must
  reject a stale result after a completed writer. A borrowed snapshot read
  must remain stable while another thread writes; a later traversal must
  reflect that completed write. No claim that all scheduler interleavings
  were explored.
- Run `cargo test --locked`, Clippy, the package Linux BUILD, its bounded
  replay/fuzz lane, and a copied-crate external consumer on the exact source.
  Check BUILD_windows as a recipe; do not claim native Windows execution.
  Run compiled global doc-shard, CI-S20, sync-boundary and corpus checks and
  normal validated feature-only and combined-main plans on a fully hydrated
  exact tree. Record changed/affected package counts and special-job flags
  separately; planning is not execution.

A finite SAT encoding of bounded edge presence, invocation/response order
and BFS/DFS state is feasible, but no solver result is claimed unless an
actual independent encoding and solver run are recorded. Local checks do not
establish a general linearizability proof, hosted CI, PR, publication or merge.
