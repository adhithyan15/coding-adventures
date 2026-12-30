# DT00Z: Rust ordinary Graph cycle depth safety

## Source and order of work

Actual source parent: `main@93c0da19644d1ab6e2aac18d2c34ccf708b070b8`.
`code/packages/rust/graph/src/algorithms.rs` blob `e9ee4ef3` has recursive
`has_cycle` visitor at lines 88–118. `graph.rs` blob `b3165410` returns sorted
neighbors in both representations and represents a matrix edge with `Some`
weight, including zero and self-loops. BUILD and BUILD_windows are both blob
`1e0ba23f`. The monolithic CHANGELOG blob is `88023bd8`, SHA-256
`5b3dd0d6c96f67123abed732c2a838ba1c9abccf11cb1078e990904f64d4b8a9`;
no `CHANGELOG.d` exists. Migrate it byte-exactly with the repository doc-shard
tool in a separate reviewed commit before a new ranked feature shard or
algorithm source edit. Preserve current-main shared metadata.

## Contract

Keep public `has_cycle(&Graph) -> bool` and its behavior. A self-loop is a
cycle; a simple undirected parent return is not. Zero-weight edges count as
present. Empty, isolated, tree, disconnected, and cycle-containing components
keep their current answers in adjacency-list and adjacency-matrix graphs.
Replace only the recursive visitor with an explicit DFS stack whose frame
records node, optional parent, owned sorted neighbor list, and next-neighbor
index. Mark nodes visited when the frame is pushed; examine one neighbor at a
time. Encountering a previously visited neighbor other than the frame's parent
reports a cycle. End-of-neighbors pops the frame. This preserves the ordinary
query's Boolean API and does not mutate the graph. Expected work is O(V+E) for
lists and O(V²) for matrices; stack/visited/neighbor storage has a conservative
O(V+E) bound. No live concurrency contract is introduced.

## Independent checks and bounded claims

Run both representations through direct empty/isolate/path/triangle/
self-loop/zero-weight/deletion-readd cases. Derive expected cycle status from
an independent union-find pass over a test-owned undirected edge set, not the
production DFS condition or `Graph.edges()` traversal. Enumerate small finite
edge masks and replay deterministic seeded action histories. Route fabricated
skipped and stale answers through the same acceptance predicate. Test a deep
list-only chain and a small matrix parity case. Run a controlled child-process
old-source recursion probe under a small stack; abort/failure of the old
source and success of the new source are bounded depth evidence, not a proof
that all stack budgets work. Keep this probe out of the package test process.

Run `cargo test --locked`, Clippy, the package BUILD, a copied-crate external
consumer, compiled scoped/global doc-shards, CI-S20, boundary/corpus, and
normal validated feature-only/combined plans. Distinguish the Windows BUILD
recipe from native Windows execution. State any inherited corpus gate failure
and any disposable P0 integration evidence separately; do not claim a clean
release before its fix merges. A finite model and replayed histories do not
constitute SAT proof; record SAT encoding feasibility without inventing one.
Require independent exact-tree/security review, CI-S19, warehouse remote
verification and a durable SHA backlog pin. No second PR/queue request while
Java edge occupies the coordinator slot.
