# C++ graph biconnected-components current-stack verification

## Scope and source

This standalone C++17 `ca::graph::biconnected_components(const Graph&)` header
is extracted from reviewed feature commit
`1989e68cda4edcdea01afc91c819a90946186ade` on
`codex/cpp-graph-biconnected-components-current-main@85ff5f3a6f9f62dd2bc20ec46148ad7eaf1406ff`.
The source parent here is durable
`warehouse/cpp-edge-connectivity-latest-main@1feba1a59d2fae34341297f450de2ebdc066bdf6`.
The ten standalone header/test/tool file blobs match the reviewed feature
commit. The parent's `graph.hpp` blob
`ac3cc30368a2d11854a17e2a20835380f36a7f3a` is unchanged by this item.
The extracted header SHA-256 is
`d366fe949c5af6fc7e8170e547c3848cbba8528deab96a900df840e6744ca130`.

The old branch had a different `graph.hpp` blob
(`e52fa94a93875f11a179ced6a5fe9fbf1107b688`) because it predates the
reviewed warehouse shortest-path weight/overflow APIs. This header relies on
public `Graph.nodes()`/`Graph.edges()` and does not invoke those changed
shortest-path APIs. No old biconnected predecessor ancestry or other old graph
algorithms are replayed. Selection main `37a14337533bd06de3cf456284b0221023455f6f`
advanced to as-of main `69568569604790e77503c4393a823fc92236d17a`
without a path change to the C++ graph package, `DT00-graph.md`, this receipt,
or `data-structures-backlog.md`. The warehouse parent still differs from main
because its reviewed shortest, vertex, and edge additions remain unmerged.

The API returns sorted vertex sets of vertex-biconnected edge blocks.
Articulation vertices may occur in multiple blocks; a bridge creates a
two-vertex block; vertices without non-loop edges create singleton blocks.
Loops and weights are ignored; this simple graph has no parallel edges.
Production uses iterative Tarjan low-link frames and an edge stack, including
a 30,000-node path regression to check recursion-free traversal.

## Independent bounded checks

For every loop-inclusive topology with one through five nodes in both graph
representations, the independent oracle enumerates non-loop edge subsets
forming simple cycles. It unions edge IDs only when they co-occur in a cycle;
bridges stay one-edge blocks, and nodes without non-loop edges become
singletons. There are `2 + 8 + 64 + 1,024 + 32,768 = 33,866` masks per
representation. Another 512 seeded sparse six- through eight-node graphs per
representation (seed `0x0B1C0A11`) use a separate DFS simple-cycle enumerator.
Figure-eight, bridge-tail, root-child, disconnected, loop and isolate controls
check exact sorted output. The 30,000-node adjacency-list path must return
29,999 two-vertex bridge blocks.

A byte-driven independent cycle model checks inputs constructing up to five
nodes in both representations. GCC AddressSanitizer and UndefinedBehaviorSanitizer
replay 20,000 inputs with seed `0x0B1C0A11`. The copied-header consumer checks
the public API independently of package test include paths. Actual temporary
mutants changing the low-link root threshold and omitting tree-edge IDs from
the edge stack must be rejected. These are bounded checks, not a proof; no
SAT/SMT solver is needed to replay the explicit finite topology and history
models, and no global SAT or proof claim is made.

## Gates and limits

GCC 14.2.0 `CXX=g++-14 bash -e ./BUILD` passed on the current stack: 105,452
base graph checks, 655,488 shortest-path checks, 206,329 vertex-connectivity
checks, 204,787 edge-connectivity checks, and 585,865 biconnected-component
checks, all with zero failures. The copied-header BCC consumer passed, the
root-threshold and tree-edge-stack mutants were rejected, and 20,000 BCC byte
inputs passed under GCC AddressSanitizer and UndefinedBehaviorSanitizer with
seed `0x0B1C0A11`. Inherited shortest/vertex/edge replay lanes also passed.
Independent correctness and CI-S19 security review passed on the staged
source and bounded evidence. The warehouse finishing commit records the exact
reviewed tree.
Native Windows and Clang are not claimed; BUILD_windows records command-order
integration only. This adds files inside the existing C++ graph package, not a
new package root. Hosted CI, merge and publication are not claimed.
