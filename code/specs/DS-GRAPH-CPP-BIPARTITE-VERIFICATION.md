# C++ graph bipartiteness verification

## Scope and base

This C++17 addition exposes `ca::graph::is_bipartite(const Graph&)` as a
whole-graph boolean query. It iteratively assigns opposite colors along every
edge, ignores edge weights, returns true for empty graphs and isolated
vertices, and returns false for any self-loop or same-color edge.

The work is stacked on reviewed C++ articulation branch
`b7a360f1e9effc07fbbb81bb5ad34eed438000e6`, whose root base is exact live main
`40bd392b4f67fb31944404b062a1cf8d62d88a33`. Live main later advanced to
`dfe7d9e27c45ac4cac2c4942bf5ee447abbe8001`; comparing `40bd392b` to that main
for `code/packages/cpp/graph`, `DT00-graph.md`, and the backlog showed no
changed paths.

## Independent models and bounded coverage

For each loop-inclusive graph topology with 1–5 nodes in both representations,
an assignment oracle tries all `2^n` two-color assignments and checks every
edge, including loops. The topology masks total
`2 + 8 + 64 + 1,024 + 32,768 = 33,866` per representation; 32,768 is the
five-node-only count. The suite also compares 512 seeded 6–18 node graphs per
representation to an independent parity-DSU implementation (seed
`0xB1B4A17E`). Tests exercise empty and isolated graphs, a self-loop, odd and
even cycles, disconnected components, negative and zero weights, and a
30,000-node path.

Two temporary copied-header mutants were rejected by the external consumer.
Changing the explicit loop rejection to `continue` failed with exit 3;
continuing instead of rejecting a same-color edge failed with exit 4. These
mutants tested loop and odd-cycle controls; the candidate header was restored
and the exact package gates passed after the controls.

The replayable byte model constructs both representations from 1–128 input
bytes and compares production output with parity DSU. GCC ASan/UBSan ran
20,000 generated inputs from seed `0xB1B4A17E`; all passed. The seed and input
index reproduce any generated case.

## Gates and limits

GCC 14.2.0 `bash BUILD` passed with strict C++17 flags. It reported 105,452
checks for the base graph suite, 115,720 for lazy iterators, 344,993 for
Bridges, 137,529 for articulation points, and 68,771 for bipartiteness, all
with zero failures. The copied-header consumer compiled `graph.hpp` and
`bipartite.hpp` from a temporary include directory with no repository include
path and passed.

The implementation uses a `std::map` color lookup: adjacency-list time is
O((V+E) log V), and adjacency-matrix row scans give O(V² log V) worst-case
time; the color map and queue use O(V) auxiliary storage. These bounded checks
are not a proof. SAT/SMT analysis was not performed or needed. Native Windows
and additional compiler results are not claimed.
