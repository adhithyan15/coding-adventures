# C++ graph bridges verification

## Scope and exact base

This C++17 addition exposes `ca::graph::bridges(const Graph&)` as a sorted
`std::vector<std::pair<std::string, std::string>>` of canonical endpoint pairs.
It walks all connected components, ignores weights, excludes self-loops, and
uses the simple undirected topology that `Graph` can represent (there are no
parallel edges). The low-link traversal is iterative and does not consume the
native call stack as path length grows.

The current-main base was `40bd392b4f67fb31944404b062a1cf8d62d88a33`, confirmed
from live main at task setup. The reviewed iterator candidate was restacked
first as `3c43afa3fa48c47ac2d904526ba2f631ede95ef1`. Path comparisons from
`d567eff5` to `40bd392b` and from `2287770d` to `40bd392b`, scoped to
`code/packages/cpp/graph`, `DT00-graph.md`, and the graph backlog, were empty.
The iterator restack gates passed on this exact tree before Bridges was added.

## Independent oracle and bounded coverage

The oracle counts connected components with a stack traversal, removes each
edge from a graph copy, and reports the canonical endpoint pair only when the
component count increases. It is independent of the low-link implementation.
For each representation, tests enumerate every loop-inclusive topology for
node counts 1 through 5: `2 + 8 + 64 + 1,024 + 32,768 = 33,866` masks per
representation; the five-node bound alone is 32,768 masks per representation.
Tests also compare 512 seeded graphs per representation with 6–18 nodes.

Explicit cases cover empty and disconnected graphs, paths, cycles, loops,
canonical sorted output, and a 30,000-node adjacency-list chain. The long-chain
case exercises the iterative traversal beyond ordinary recursive stack depth.
Two deliberately faulty test classifiers report a visited ancestor edge and a
self-loop as bridges; the independent oracle rejects both. Separate temporary
header mutants changed the low-link `>` test to `>=` and injected loop output;
the copied-header consumer exited 1 for each mutant while the unmutated
consumer passed.

The byte model builds both graph representations from deterministic input
bytes and compares bridges with the same edge-removal definition. GCC
AddressSanitizer/UBSan ran 20,000 generated inputs of 1–128 bytes using seed
`0x00B12D63`; all passed. The seed and byte index reproduce a generated input.

## Gates and limits

GCC 14.2.0 `bash BUILD` passed under strict C++17 flags. It reported 105,452
checks for the existing graph suite, 115,720 for lazy iterators, and 344,993
for bridges, all with zero failures. The standalone consumer copied
`graph.hpp` and `bridges.hpp` into a temporary include directory and compiled
without a repository include path; it passed on both the triangle and a
disconnected component with a self-loop.

The iterative implementation uses ordered maps for discovery and low-link
lookups. Its adjacency-list bound is O((V+E) log V); matrix row scans give
O(V² log V) worst-case time. Auxiliary traversal storage is O(V+E). The test
domain is bounded and does not constitute a general proof. SAT/SMT analysis was
not useful for this graph algorithm and was not performed. Clang/libFuzzer,
native Windows, and a multi-compiler run are unavailable here and are not
claimed.
