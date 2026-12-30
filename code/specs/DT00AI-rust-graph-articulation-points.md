# DT00AI: Rust Graph articulation points

Status: spec first, before source. This is a bounded ordinary undirected Graph
query on `main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`; `graph.rs` is
`b3165410`, `algorithms.rs` is `e9ee4ef3`, `lib.rs` is `c987509a`, both BUILD
recipes are `1e0ba23f`, and the tracked monolithic changelog is `88023bd8`.
The separate iterative-cycle, bipartite and bridges warehouse branches are
unmerged. This item adds an isolated module and a lib export, leaving their
algorithm/source files and Graph storage untouched.

## Contract

`articulation_points(&Graph) -> BTreeSet<String>` returns each vertex whose
removal, together with its incident edges, increases the undirected graph's
number of connected components. The result is owned, lexically ordered and
contains each label once. Empty, isolated and self-loop-only graphs return an
empty set. A zero-weight edge is still an edge. Every disconnected component
is examined; an articulation in one component remains in the result even if
other components are disconnected. Both `GraphRepr::AdjacencyList` and
`GraphRepr::AdjacencyMatrix` must have the same result. The query neither
mutates Graph nor adds a new failure mode. The input is the concrete simple
undirected `Graph`; no directed or arbitrary `TraversalGraph` promise is made.

Implement Tarjan discovery/low-link with an explicit stack of owned frames and
next-neighbor indices, never recursion. Discover a child before pushing it;
ignore a self-loop and skip the undirected parent edge. On child completion,
propagate its low value to its parent. A non-root vertex is a cut vertex when
any DFS child has `low(child) >= discovery(parent)`; a root is a cut vertex only
with more than one DFS tree child. The root rule must not be replaced by the
non-root rule. Graph nodes and neighbors are sorted; the result is a set, not
an order-of-visitation API. `Graph::nodes()` is called once for roots and
`Graph::neighbors(node)` once per discovered vertex.

Assuming bounded string-comparison cost, conservative time is
O((V+E) log(V+1)) for list storage and
O(V²+(V+E) log(V+1)) for matrix storage because Graph sorting and set
insertions have logarithmic cost while matrix neighbors scan rows. Auxiliary
storage, including owned neighbor frames and result, is O(V+E). These are
asymptotic bounds, not measured performance claims.

## Independent acceptance

Use a test-owned node set and unordered canonical edge set. The oracle builds
its own adjacency, counts components before deletion, then counts components
after deleting each candidate vertex and incident edges. It must not call the
production low-link routine or Graph neighbor traversal to determine expected
cut vertices. Exhaust all 1,024 simple-edge masks on five registered nodes in
two node/edge registration orders and both representations. Include direct
zero-weight, self-loop, isolate, disconnected, node/edge remove/re-add and
lexically unusual label cases. Run persistent deterministic seeded mutation
histories and a separate bounded byte corpus, checking after every action with
seed/step diagnostics and explicit replay selectors. Feed observed and
fabricated skipped/stale-after-mutation sets to the same model acceptance
predicate. A 12,000-node list chain checks depth without quadratic matrix
storage. Execute a root-child comparison mutant and show the independent
model rejects it; restore the source. An offline external consumer must copy
crate source outside the workspace, build with a fresh lockfile and `--locked`,
and exercise both representations and result ownership.

Run the official locked Cargo BUILD, package rustfmt check and Clippy. The
unchanged Windows BUILD recipe may be inspected, not claimed as natively run.
Migrate the monolithic changelog byte-exactly to ranked shards in a separate
reviewed commit before adding the feature shard. Check compiled scoped/global
doc shards, CI-S20, source boundary, build-tool corpus and exact-stack
human-language corpus; the last currently inherits the engram-docs
comment-only false-positive failure. A clean disposable integration with the
separately reviewed P0 fix may be tested but is not an exact-stack pass.
Run normal validated feature-only and combined plans, record exact optional
job flags and orphan status, and distinguish planner selection from executed
BUILD or hosted CI. Finite vertex deletion is not SAT/SMT: although a bounded
encoding is feasible, no certificate or unbounded proof is claimed. Require
independent exact-tree review, CI-S19/security and fresh warehouse remote
verification. PR, hosted CI, merge and any second queue request remain held
until the P0 release prerequisite and coordinator sequence permit them.
