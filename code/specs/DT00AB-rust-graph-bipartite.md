# DT00AB: Rust Graph bipartite query

Status: spec-first; implementation and release evidence pending.

## Source and scope

This item starts from `main@d81787de0f7f66d2c7795090a70dedd0c86008ef`.
The ordinary Rust graph source blobs are `graph.rs@b3165410`,
`algorithms.rs@e9ee4ef3`, and `lib.rs@c987509a`; both BUILD recipes are
`1e0ba23f`. There is no existing bipartite API. Keep `algorithms.rs` unchanged
because a separate unreleased iterative-cycle branch edits it. Add an isolated
`src/bipartite.rs` module and a `lib.rs` re-export only. Do not change graph
storage, edge weights, or existing traversal APIs.

Before feature source, separately migrate the tracked Rust graph monolithic
`CHANGELOG.md@88023bd8` into ranked shards using the repository doc-shard tool.
The rendered ignored view must reproduce its SHA-256
`5b3dd0d6c96f67123abed732c2a838ba1c9abccf11cb1078e990904f64d4b8a9`
byte-for-byte. Shared doc-shard metadata must preserve current-main entries.

## Contract

Export `is_bipartite(graph: &Graph) -> bool`. The function does not mutate the
graph. It colors all connected components using an explicit queue and owned
node labels; it never recurses. Empty graphs, isolated nodes, paths and even
cycles return `true`. Any self-loop or odd cycle, including in a disconnected
component, returns `false`. Edge presence comes from `Graph::neighbors`, so a
zero-weight edge is still an edge. Both adjacency-list and adjacency-matrix
representations must agree. There is no missing-node input or new public error
variant: roots come from `Graph::nodes()` and all queried neighbors are graph
nodes; an internal missing-node result would violate Graph's own invariant.

`Graph::nodes()` and `neighbors()` return lexically sorted labels, but this
Boolean result has no iteration-order contract. Adjacency-list time is
O(V+E); adjacency-matrix neighbor row scans make time O(V²). Queue/color
storage uses O(V) auxiliary memory, excluding Graph's owned neighbor results.

## Evidence and limits

Tests must cover both representations, empty/isolate/disconnected components,
self-loops, zero-weight edges, odd/even cycles, removal and re-addition, and a
12,000-node list chain. A test-owned edge-set oracle must enumerate all color
assignments for bounded finite graphs without calling production bipartite
logic. Use the same acceptance predicate for production results and executed
fabricated skipped-odd-cycle or stale-after-mutation negatives. Record seeded
mutation histories and a byte-seed fuzz corpus with a replay selector and
seed/step diagnostics. The finite domain and schedule count must be stated
exactly in the receipt. A copied-crate consumer must compile and run offline,
independent of the source checkout. Run `cargo test --locked`, Clippy and the
package BUILD on Linux; `BUILD_windows` is a recipe review unless actually run.

Run scoped/global compiled changelog checks, CI-S20, boundary and corpus
checks, and normal validated feature-only and combined plans. The current-main
human-language corpus gate has an inherited engram-docs comment-only false
positive; distinguish its exact-stack failure from any disposable integration
simulation with the separately reviewed P0 fix. CI-S19 history, secret scan,
trigger/open-PR checks, independent exact-tree review and fresh remote fetch
precede durable warehouse claims. No PR or second queue request is made while
the corpus-fix request is pending.

A finite 2-colorability instance can be encoded in SAT with one Boolean per
node and one inequality clause pair per edge; a self-loop is immediately
unsatisfiable. Feasibility of that encoding is not a solver run or proof for
unbounded graphs. Bounded enumeration, replay and depth tests support only the
tested cases.
