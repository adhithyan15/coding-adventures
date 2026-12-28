# C++ lazy traversal ranges verification

## Scope and base

This candidate adds `bfs_range` and `dfs_range` as C++17 forward ranges while
retaining eager `bfs` and `dfs`. The isolated worktree is based on exact live
main `d567eff5d620dd1568469c780c0c2e518c328cbb`. The iterator implementation
and its tests were extracted from the existing `23bf328` candidate; the
snapshot-cost documentation/header clarification from `14ca689` was adapted
onto the newer main docs. No old-branch graph implementation or unrelated
ancestry is carried.

Live main later advanced to `2287770d0c2e02094c094fc717e6e522d8cacaca`.
Comparing `d567eff5..2287770` for `code/packages/cpp/graph`,
`code/specs/DT00-graph.md`, and the backlog produced no changed paths, so the
iterator candidate is path-disjoint from that advance.

Each range validates a missing start at factory call, copies the complete
`Graph` value including properties, and owns that snapshot. Each `begin()`
starts independent traversal state; output follows the existing eager BFS/DFS
order and is produced lazily. Tests cover early stop, copied cursors, repeat
iteration, graph edits after factory return, and source destruction. Concurrent
mutation during snapshot copying is unsupported.

## Exact package BUILD

On GCC 14.2.0, `bash BUILD` passed under strict C++17 flags (`-pedantic-errors`,
`-Wall -Wextra -Werror`). The existing graph suite reported 105,452 checks and
the iterator suite reported 115,720 checks, with zero failures. The iterator
test exhausts every loop-inclusive undirected topology for 1–4 nodes and every
start node in both representations: 4,306 topology/start cases per
representation. It compares full and prefix BFS/DFS output with eager APIs and
an independent reachable-once traversal oracle. It also checks 512 seeded
graphs per representation.

The copied-public-header consumer passed: the script copied `graph.hpp` and
`graph_iterators.hpp` into a temporary include directory, compiled without a
repository include path, and checked eager parity, prefix stop, and independent
cursor behavior. A negative control removed the iterator DFS neighbor reversal
in a temporary header copy; the iterator test rejected that faulty build with
exit 1, failing eager-order and prefix parity checks. The candidate source was
not modified by this control.

## Sanitized replayable differential campaign

Clang/libFuzzer is not installed, so the optional libFuzzer script was not
claimed or run. Instead, GCC compiled the same `LLVMFuzzerTestOneInput` target
with AddressSanitizer and UndefinedBehaviorSanitizer and a small deterministic
driver. The driver generated 20,000 inputs of 1–128 bytes from LCG seed
`0xC0FFEE42`; every input compared lazy BFS/DFS with eager traversal for both
representations and checked prefixes. All 20,000 passed. A failing input is
replayable by rerunning that seed and input index.

The Windows BUILD scripts were updated but not run on this Linux host. No
Clang libFuzzer, native Windows, SAT, or general proof result is claimed.
