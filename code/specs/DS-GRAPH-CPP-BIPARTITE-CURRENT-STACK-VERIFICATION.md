# C++ graph bipartite current-stack verification

## Source and contract

This bounded candidate adds standalone C++17
`ca::graph::is_bipartite(const Graph&)` from reviewed feature commit
`8155d0d820d029422c50e2b47206a73b434250b5` onto durable
`warehouse/cpp-eulerian-trail-latest-main@a1e84bc93c9cf613cbd5628e3a745ffdb660498e`.
The nine feature header/test/tool/consumer/fuzz blobs are copied from that
commit; the separate copied-header negative-control script is new to this
restack. No `graph.hpp` or predecessor algorithm source changes. The header
uses the stable public `Graph::nodes()` and `Graph::neighbors()` API. The
warehouse parent's `graph.hpp` blob is
`ac3cc30368a2d11854a17e2a20835380f36a7f3a`; as-of main
`0a3a84f20aef4e24d747ce12bd179323dadd8e9e` has blob
`e52fa94a93875f11a179ced6a5fe9fbf1107b688` because the warehouse stack
contains unmerged shortest-path additions. Its `BUILD` also differs because
the warehouse stack carries standalone graph work. The latest main has no
`bipartite.hpp`; the advancement since the prior selected main has no
`code/packages/cpp/graph/**`, `code/specs/DT00-graph.md`, or shared data
structures backlog changes. This candidate does not claim merge or release.

The query colors all connected components iteratively. Empty graphs and
isolates return true. A loop or same-color edge returns false. Weights do not
affect two-colorability; this `Graph` has no parallel edges.

## Bounded verification

Tests compare both representations on every loop-inclusive topology of one
through five nodes: `2 + 8 + 64 + 1,024 + 32,768 = 33,866` topologies per
representation. A separate assignment oracle tries every `2^n` two-color
assignment and checks the graph's edge list, including loops. A parity-DSU oracle
checks 512 seeded 6–18-node graphs per representation (seed `0xB1B4A17E`).
Directed controls cover empty/isolated/disconnected graphs, loops, odd and
even cycles, negative and zero weights. A 30,000-node path exercises the
iterative depth bound. The byte driver builds both representations from each
input and compares output to parity DSU; GCC ASan/UBSan replays 20,000
generated 1–128-byte inputs with the same seed and reproducible index.
The external consumer compiles copied public `graph.hpp` and `bipartite.hpp`
headers only. Two actual temporary copied-header mutants change loop and
same-color rejection; the consumer must reject them at its respective loop
and odd-cycle control.

On this exact candidate source, `CXX=g++-14 bash -e ./BUILD` passed with
GCC 14.2.0. The package reported 105,452 base graph, 655,488 shortest-path,
206,329 vertex-connectivity, 204,787 edge-connectivity, 585,865
biconnected-component, 344,993 Bridges, 705,729 two-edge-component,
145,045 Eulerian, and 68,771 bipartite checks, each with zero failures.
The copied-header consumer passed, the new script executed and rejected both
temporary loop/same-color mutants, and the 20,000-input ASan/UBSan bipartite
replay passed. The source header SHA-256 is
`8c9c557a4aec11f0c7ed77057235599a3d93abce1e84b5b13aab85e80c552c4a`.
Independent exact-tree correctness/security review passed on the staged
candidate. The finishing commit identifies the final reviewed tree.

`BUILD_windows` records command order;
native Windows, Clang and hosted CI were not run here. Ordered color map
lookups cost O(log V); adjacency-list time is O((V+E) log V), while matrix row
scans cost O(V² log V) worst-case, and the color map/queue use O(V) auxiliary
space. These bounded checks are evidence, not a proof; no SAT/SMT result is
claimed.
