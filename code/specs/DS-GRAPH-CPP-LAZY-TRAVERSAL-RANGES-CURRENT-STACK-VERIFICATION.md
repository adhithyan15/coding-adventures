# C++ graph lazy traversal ranges current-stack verification

## Source and contract

This bounded candidate adds the standalone C++17 `bfs_range` and `dfs_range`
from reviewed feature commit `20d2c52d7f81b466ff9b91dc27c49d5e17cb4338`
onto durable
`warehouse/cpp-articulation-points-latest-main@483e344675822f354552cabfd9b99a23df356fbe`.
The eight feature header/test/tool/consumer/fuzz blobs are copied from that
commit; deterministic GCC sanitizer replay and a copied-header DFS-order
negative-control script are new in this restack. No `graph.hpp` or eager
algorithm source changes. The header uses public Graph copying and
`neighbors()` calls. The warehouse parent's `graph.hpp` blob is
`ac3cc30368a2d11854a17e2a20835380f36a7f3a`; as-of main
`8b4f380bc375b715985b4fff53bc390d3907b2f2` has blob
`e52fa94a93875f11a179ced6a5fe9fbf1107b688`, because the warehouse stack
contains unmerged shortest-path additions. Its BUILD also differs due to
prior standalone graph work. Main lacks `graph_iterators.hpp`, and the
`ae0c7dda..66edb0cc` and `66edb0cc..8b4f380b` advances change no C++
graph/DT00 graph/shared DS backlog paths. This candidate does not claim
merge or release.

Both factories validate the start immediately and copy the entire Graph
value, including properties. Later source edits or destruction do not alter
the range. Each `begin()` starts independent traversal state; copied cursors
retain their positions. Complete output matches eager BFS/DFS order and
visits each reachable node once, while consumers can stop early. Concurrent
source mutation during capture is unsupported. Lazy output does not imply
cheap construction: copying a matrix alone costs O(V²) work and storage.

## Bounded verification

For each representation, focused tests enumerate every loop-inclusive
topology of one through four nodes and every start: 4,306 topology/start
cases per representation. Full and prefix output are compared with eager
traversal, while an independently traversed reachable set checks omission
and duplication. The suite also checks 512 seeded 1–12-node cases per
representation, missing-start error/timing, early stop, copied and independent
cursors, repeated iteration, post-capture edits and source destruction.
The copied-header external consumer validates eager parity and cursor
behavior using only copied `graph.hpp` and `graph_iterators.hpp`. A new
negative control removes DFS neighbor reversal in a temporary header copy;
the consumer must reject the wrong order. The same existing byte target is
driven by 20,000 generated inputs of 1–128 bytes with seed `0xC0FFEE42`
under GCC ASan/UBSan; seed and index reproduce any failure.

On this exact candidate source, `CXX=g++-14 bash -e ./BUILD` passed under
GCC 14.2.0. The package reported 105,452 base graph, 655,488 shortest-path,
206,329 vertex-connectivity, 204,787 edge-connectivity, 585,865
biconnected-component, 344,993 Bridges, 705,729 two-edge-component,
145,045 Eulerian, 68,771 bipartite, 137,529 articulation, and 115,720
iterator checks, each with zero failures. The copied-header consumer passed;
the new script executed and rejected the DFS-order mutant; and the
20,000-input GCC ASan/UBSan iterator replay passed. The source header blob
is `0a3a6d3244f7f7bd0f41f4dfd57d7284734aa466`.
Independent exact-tree correctness/security review passed on the staged
candidate. The finishing commit identifies the final reviewed tree.

The separate optional Clang/libFuzzer script was not run. `BUILD_windows`
records command order; native Windows and hosted CI were not run. This is
bounded evidence, not a general proof or SAT/SMT result.
