# C++ graph edge-connectivity current-stack verification

## Scope and source

This standalone C++17 `ca::graph::edge_connectivity(const Graph&)` header is
extracted from the reviewed `codex/cpp-graph-edge-connectivity-current-main`
candidate at `b83629ab7d28bccc57c7c7e8562a45e6bd54247d` (feature commit
`2f27e5bc`). The source parent is the durable
`warehouse/cpp-vertex-connectivity-latest-main@472bceb1fddd105d7da4bf92f1928023feac0411`.
The candidate adds the standalone edge feature; it does not replay that old
branch's biconnected-component ancestry or change the parent's `graph.hpp`
blob `ac3cc30368a2d11854a17e2a20835380f36a7f3a`. The extracted header
SHA-256 is
`6b8a3f017caf4df4b2372f5678a5d32542922647bb5fbcb7cb6f3cbac290f58c`.
The selection main is `faa2a754` (the parent of the prior C++ warehouse
stack). At verification time `origin/main` was
`37a14337533bd06de3cf456284b0221023455f6f`; the `faa2a754..37a14337`
mainline path diff was empty for the C++ graph package, `DT00-graph.md`, this
receipt, and `data-structures-backlog.md`. This does not mean the warehouse
stack matches main: main's `graph.hpp` blob is `e52fa94a93875f11a179ced6a5fe9fbf1107b688`,
while the warehouse parent's blob is `ac3cc30368a2d11854a17e2a20835380f36a7f3a`.
That parent carries the unmerged reviewed shortest-path weight and overflow
APIs. The edge-connectivity header uses the unchanged public `Graph.nodes()`
and `Graph.edges()` contract, and this item makes no new `graph.hpp` edit.

The API returns the minimum number of unit-capacity non-loop edges crossing a
nontrivial vertex cut. It uses deterministic Stoer-Wagner phases and public
`Graph.nodes()`/`Graph.edges()`. Weights and loops do not affect the cut;
parallel edges are not representable. Empty, singleton, and disconnected
graphs return zero. The implementation and ten focused added feature files
retain their reviewed source blobs; the BUILD, Windows command, README,
changelog, DT00 and backlog integration is additive to the current stack.

## Independent bounded checks

The test's raw-edge oracle enumerates anchored nontrivial vertex cuts, with
node zero fixed on one side, and counts the crossing non-loop edges directly.
It does not call the production cut routine or use its phase logic. All
loop-inclusive topologies with 1–5 nodes are covered: `2 + 8 + 64 + 1,024 +
32,768 = 33,866` masks per representation, each in forward and reverse node
and edge insertion order. Another 256 seeded 6–12-node adjacency models are
checked per representation and insertion order (seed `0xED6EC011`). Directed
controls include K2, triangle, K5, disconnected, figure-eight, empty,
singleton and loop-only cases.

The copied-header external consumer checks the public header apart from the
package's test include path. A byte-driven independent anchored-cut model
covers up to eight nodes. GCC AddressSanitizer and UndefinedBehaviorSanitizer
replay 20,000 inputs with seed `0xED6EC011`. Actual copied-header mutants
returning an incorrect count and erasing unit capacities must both be rejected
by the controls. These checks are bounded evidence, not a proof of all graphs;
SAT/SMT is not useful for this deterministic cut implementation here.

## Exact gates and limits

GCC 14.2.0 `CXX=g++-14 bash -e ./BUILD` passed on this current stack. It
reported 105,452 base graph checks, 655,488 shortest-path checks, 206,329
vertex-connectivity checks, and 204,787 edge-connectivity checks, all with
zero failures. The build also ran the copied-header consumers, rejected the
actual faulty-count and zero-capacity cut mutants, and passed 20,000 edge
byte inputs under GCC AddressSanitizer and UndefinedBehaviorSanitizer with
seed `0xED6EC011` (along with the inherited shortest/vertex replay lanes).
Independent correctness and CI-S19 security review passed on the staged
source and bounded evidence. The warehouse finishing commit records the exact
reviewed tree.

Native Windows and Clang were not run; BUILD_windows supplies command-order
integration only. This adds files within the existing C++ graph package, so
it creates no package root. Hosted CI, merge, and publication are not claimed.
