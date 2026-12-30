# DT00AH — Rust Graph bridges

## Source boundary and public contract

On `main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`, ordinary
Rust graph sources are `graph.rs@b3165410`,
`algorithms.rs@e9ee4ef3`, `lib.rs@c987509a`, both BUILD recipes
`@1e0ba23f`, and tracked monolithic `CHANGELOG.md@88023bd8`.
Add an isolated `bridges.rs` module and re-export
`bridges(&Graph) -> BTreeSet<(String, String)>` from `lib.rs`.
Leave `graph.rs` and `algorithms.rs` unchanged to avoid overlap with
the held iterative-cycle warehouse stack. The concrete undirected
Graph is the contract; no live generic traversal trait is added.

A bridge is a present undirected edge whose deletion increases the
number of connected components. Each returned pair is lexically
canonical (`left < right`), and the `BTreeSet` provides deterministic
pair ordering. A self-loop is never a bridge. Present zero-weight edges
count in both adjacency-list and matrix representations; weights do
not affect connectivity. Empty, isolated, disconnected and deleted/
re-added states obey the same rule. The query does not mutate Graph.
An immutable borrow prevents concurrent owner mutation during the
query. `Graph.nodes()` and `Graph.neighbors()` have sorted labels;
their existing-node lookup is an internal invariant, not a new public
error result.

Use iterative undirected Tarjan discovery/low-link traversal with
owned neighbor-index frames. Mark a node discovered when its frame
is pushed, skip only the undirected parent edge, propagate child low
links when popping, and insert a canonical pair only when
`low[child] > discovery[parent]`. Other visited edges and self-loops
must not be reported. With bounded string comparisons, sorted Graph
node/neighbor results and `BTreeSet` insertion give conservative
adjacency-list time O((V+E) log(V+1)); matrix row scans give
O(V² + (V+E) log(V+1)). Materialized frame neighbors and traversal
state use O(V+E) auxiliary space. A 12,000-edge list path must not
overflow the call stack.

## Evidence and release boundary

Record a reviewed P1 backlog row and this spec in separate commits.
Before the feature shard, migrate the monolithic Rust graph changelog
with the repository doc-shard CLI in its own commit. Its ignored
rendered bytes must match the tracked parent exactly; run scoped and
global compiled shard checks and CI-S20 on a complete-tree simulation.

Unit tests cover both representations, zero-weight edges, self-loops,
isolates, disconnected graphs, deletion/re-add, canonical pairs and
nonmutation. A test-owned unordered edge set computes component
counts before and after each edge deletion without using production
low links or Graph neighbor traversal. Exhaust at most five-node
simple-edge masks with two registration orders; run persistent
deterministic mutation histories and a selectable byte-seed corpus,
checking after every step with seed/step diagnostics. Feed fabricated
skipped/stale outcomes through the same acceptance predicate. Execute
a controlled `>` to `>=` low-link mutant and record rejection, then
restore source. A copied-source standalone crate consumer must build
offline and locked, apart from the original checkout.

Run the official `cargo test --locked`/BUILD, formatting and package
Clippy, then complete-tree global shards, CI-S20, boundary, build-tool
and human-language corpus checks. The exact stack currently inherits
the engram-docs comment-only corpus failure; a disposable clean merge
with the independently reviewed P0 classifier is integration evidence
only. Run normal validated feature-only and fresh-main combined plans,
inspect all optional-job flags and orphan status. The Windows BUILD is
recipe evidence unless executed on Windows. Finite connectivity can
be encoded for SAT, but enumeration is not a solver certificate.
Require exact-source independent review, CI-S19 history/security and
prepush gates, fresh warehouse remote verification and durable backlog
pin. No PR or second queue request while the P0 corpus item is queued.
