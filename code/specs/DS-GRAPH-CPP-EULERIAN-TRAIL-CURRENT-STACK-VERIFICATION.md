# C++ graph Eulerian trail current-stack verification

## Source and contract

This bounded candidate adds the standalone C++17
`ca::graph::eulerian_trail(const Graph&)` from reviewed feature commit
`ba0bfb970aedc11d10044d00fde85d9d6a12d6d8` onto durable
`warehouse/cpp-two-edge-components-latest-main@967250092746aaac9a28104dd4faf5a66c3f1fb5`.
The ten feature header/test/tool/consumer/fuzz blobs are copied from that
commit; no `graph.hpp` or predecessor algorithm source is changed. The header
uses the stable public `Graph::nodes()` and `Graph::edges()` API. The warehouse
parent's `graph.hpp` blob is `ac3cc30368a2d11854a17e2a20835380f36a7f3a`;
as-of main `0a3a84f20aef4e24d747ce12bd179323dadd8e9e` has blob
`e52fa94a93875f11a179ced6a5fe9fbf1107b688` because the warehouse stack
contains as-yet unmerged shortest-path additions. Its `BUILD` also differs
because this stack carries prior standalone graph work. The advance from
`111acb15583d713d34f24a39a02297702f9fa9c3` to that main changes no
`code/packages/cpp/graph/**`, `code/specs/DT00-graph.md`, or shared data
structures backlog paths; the later `f644918b..0a3a84f2` scoped diff is
also empty. This candidate does not claim a merge or release.

The API returns an engaged empty vector for an edge-free graph, including
isolates, and `std::nullopt` if no edge-once trail exists. For graphs with
edges, isolates are ignored; edge-bearing support must be connected and have
zero or two odd-degree vertices. Each loop adds two degree incidences and is
traversed once. Edge weights are ignored; `Graph` has no parallel edges.
Canonical edge IDs and sorted incidence lists make the route deterministic.

## Bounded verification

The focused tests compare both representations on every loop-inclusive
topology of one through five nodes: `2 + 8 + 64 + 1,024 + 32,768 = 33,866`
topologies per representation. An independent edge-ID backtracking walk
checks existence, and a separate route validator requires `E+1` nodes and
each canonical edge ID exactly once. A separate degree/connectivity oracle
checks 512 seeded 6–18-node graphs per representation. Directed cases cover
empty/isolated graphs, loops, paths, cycles, disconnected edge-bearing
components and weighted controls. A 30,000-node path tests iterative depth.
The byte driver replays 20,000 inputs of 1–128 bytes from seed `0x0E017A11`
under GCC ASan/UBSan; the seed and index reproduce a failure. Copied-header
consumer and two executed false-existence/truncated-route mutants check the
public contract and negative controls.

On this exact candidate source, `CXX=g++-14 bash -e ./BUILD` passed with
GCC 14.2.0. The package reported 105,452 base graph, 655,488 shortest-path,
206,329 vertex-connectivity, 204,787 edge-connectivity, 585,865
biconnected-component, 344,993 Bridges, 705,729 two-edge-component, and
145,045 Eulerian checks, each with zero failures. The copied-header consumer
passed, both actual copied-header mutants were rejected, and the 20,000-input
ASan/UBSan Eulerian replay passed. The source header SHA-256 is
`a5f2c1e48d51ce104775b86e41adc8be0b2a20df49d3bb7affa68bc18130e011`.
Independent exact-tree correctness/security review passed on the staged
candidate. The finishing commit identifies the final reviewed tree.

`BUILD_windows` records command order; Windows, Clang and hosted CI were not
run here. Sorting adds O(E log E) work after edge enumeration, `std::map`
indexing adds logarithmic lookup cost, and matrix enumeration scans O(V²)
cells. The iterative traversal uses O(V+E) auxiliary state. These bounded
checks are evidence, not a proof; no SAT/SMT result is claimed.
