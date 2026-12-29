# C++ articulation points current-stack verification

## Source and contract

This bounded candidate adds standalone C++17
`ca::graph::articulation_points(const Graph&)` from reviewed feature commit
`95cedc267c9e9fe6e28dd07d219436b03e1b4494` onto durable
`warehouse/cpp-bipartite-latest-main@3d6bbdab294c6076bca9cfc3d628e0230bcac9f3`.
The nine feature header/test/tool/consumer/fuzz blobs are copied from that
commit; the copied-header negative-control script is new to this restack.
No `graph.hpp` or predecessor algorithm source changes. The header uses
stable public `Graph::nodes()` and `Graph::neighbors()` calls. The warehouse
parent's `graph.hpp` blob is `ac3cc30368a2d11854a17e2a20835380f36a7f3a`;
as-of main `ae0c7dda474cfd86b7a7b6eb87f421dc90bb2ef7` has blob
`e52fa94a93875f11a179ced6a5fe9fbf1107b688`, because the warehouse stack
contains unmerged shortest-path additions. `BUILD` also differs because this
stack carries prior standalone graph work. Main lacks `articulation_points.hpp`.
This candidate does not claim merge or release.
The `0a3a84f2..ae0c7dda` advance changes no C++ graph, DT00 graph or shared
data-structures backlog paths.

A returned node is an articulation point exactly when its removal and the
removal of its incident edges increases the graph's original connected-
component count. The query handles disconnected components, ignores edge
weights/properties, and does not treat isolates or loops as cuts. Iterative
low-link frames use root child count `> 1` and non-root
`low(child) >= discovery(parent)`; output is sorted.

## Bounded verification

The independent oracle counts components with its own stack traversal, then
removes each vertex from a graph copy and checks whether the count increases.
Tests cover every loop-inclusive topology of one through five nodes in both
representations: `2 + 8 + 64 + 1,024 + 32,768 = 33,866` topologies per
representation, plus 512 seeded 6–18-node graphs per representation (seed
`0xA471C0DE`). Directed cases cover empty/disconnected graphs, loops, roots
with zero/one/multiple children and equality at a non-root low-link threshold.
A 30,000-node adjacency-list path must return all 29,998 internal nodes.
The byte driver replays 20,000 generated inputs of 1–128 bytes under GCC
ASan/UBSan using seed `0xA471C0DE`; seed and index reproduce a failure.
The external consumer compiles copied public `graph.hpp` and
`articulation_points.hpp` only. Two actual temporary copied-header mutants
change root `child_count > 1` to `> 0` and non-root `>=` to `>`; the consumer
must reject them at its one-child and equality controls, respectively.

On this exact candidate source, `CXX=g++-14 bash -e ./BUILD` passed with
GCC 14.2.0. The package reported 105,452 base graph, 655,488 shortest-path,
206,329 vertex-connectivity, 204,787 edge-connectivity, 585,865
biconnected-component, 344,993 Bridges, 705,729 two-edge-component,
145,045 Eulerian, 68,771 bipartite and 137,529 articulation checks, each
with zero failures. The copied-header consumer passed, the new script
executed and rejected both temporary root/threshold mutants, and the
20,000-input ASan/UBSan articulation replay passed. The source header SHA-256
is `bbe815df2dffb3113b104114f54df9d8de9d9a6672675b957726c2281f4a94f0`.
Independent exact-tree correctness/security review passed on the staged
candidate. The finishing commit identifies the final reviewed tree.

`BUILD_windows` records command order; native Windows, Clang and hosted CI
were not run here. Ordered discovery/low-link maps give O((V+E) log V)
adjacency-list time; matrix row scans give O(V² log V) worst-case time.
Retained neighbor copies in DFS frames use O(V+E) auxiliary storage for
adjacency lists and O(V²) worst-case for matrices. These bounded checks are evidence,
not a proof; no SAT/SMT result is claimed.
