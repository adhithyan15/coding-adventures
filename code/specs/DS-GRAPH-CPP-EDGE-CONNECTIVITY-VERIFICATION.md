# C++ graph edge-connectivity verification

## Scope and base

This C++17 addition exposes `ca::graph::edge_connectivity(const Graph&)` as a
`std::size_t` count of unit edges crossing a minimum nontrivial vertex cut. It
is stacked on reviewed biconnected branch `85ff5f3a6f9f62dd2bc20ec46148ad7eaf1406ff`,
rooted at exact main `40bd392b4f67fb31944404b062a1cf8d62d88a33`. Live main later
advanced to `56ca5cb462cc0b6088956e8dd073dc5eb340ac0d` (parent
`3e964fd4eb727cf94ed1d4bf3698eadf4aca18c5`); its commit path is disjoint from
the C++ graph package, `DT00-graph.md`, and this backlog.

The implementation uses deterministic Stoer–Wagner phases with unit capacity
for each simple undirected non-loop edge. Sorted node IDs break phase ties.
Weights and loops are ignored; parallel edges are not representable. Empty,
singleton, and disconnected graphs return zero.

## Independent models and bounded coverage

For every loop-inclusive topology with 1–5 nodes in both representations, an
independent model builds its canonical edge list directly from the topology
mask, then enumerates anchored nontrivial cuts: node zero stays on one side and
all other assignments are tried except the all-one-side cut. Each cut counts
crossing non-loop edges. The topology masks total
`2 + 8 + 64 + 1,024 + 32,768 = 33,866` per representation. Each case checks
forward and reversed node/edge insertion order against the same oracle.

The suite also checks 256 seeded 6–12 node adjacency models (seed
`0xED6EC011`) in both representations and both insertion orders. Explicit
fixtures assert K2=1, a triangle=2, K5=4, disconnected=0, figure-eight=2,
empty/singleton, and loop-only behavior. The byte model directly builds an
edge list from inputs and enumerates anchored cuts for graphs of up to eight
nodes; GCC ASan/UBSan ran 20,000 replayable inputs with seed `0xED6EC011`.
The copied-header consumer passed. Actual copied-header mutants that return a
wrong cut count or erase all unit capacities were rejected.

## Gates and limits

GCC 14.2.0 `sh BUILD` passed with strict C++17 flags. The package reported
105,452 base graph checks, 115,720 iterator checks, 344,993 Bridges checks,
137,529 articulation checks, 68,771 bipartite checks, 145,045 Euler checks,
705,729 two-edge-component checks, 585,865 biconnected-component checks, and
204,787 edge-connectivity checks; all had zero failures. The copied-header
consumer passed, GCC ASan/UBSan passed 20,000 replay inputs (seed
`0xED6EC011`), and both faulty-count and zero-capacity cut mutants were
rejected. The header SHA-256 is
`6b8a3f017caf4df4b2372f5678a5d32542922647bb5fbcb7cb6f3cbac290f58c`.

Clang and native Windows are not claimed. This item adds files inside the
existing C++ graph package and does not add a package root; the sparse clone
lacks `code/scripts/build_tool_conformance.py`, so boundary sync is not run.
SAT/SMT and a general proof are not claimed. The exhaustive small cuts and
seeded models are bounded evidence.
