# C++ two-edge-connected components current-stack verification

## Scope and source

This standalone C++17 `ca::graph::two_edge_connected_components(const Graph&)`
header and its ten focused feature files are extracted byte-for-byte from the
reviewed `codex/cpp-graph-two-edge-components-current-main@69b94af0f9db7e4402812f7e021a06dd032f4ed1`.
The source parent is durable
`warehouse/cpp-bridges-latest-main@45c98994eafaadd672f4d3b230b252ade921bd40`.
Its `bridges.hpp` blob `a4d061c083db17187d025ace6322ffdd99751690`
matches the old feature's dependency exactly, and its `graph.hpp` blob
`ac3cc30368a2d11854a17e2a20835380f36a7f3a` is unchanged by this item.
The extracted two-edge header SHA-256 is
`8ac6044a6bc592c7de6750e6e9a1042b0b6d39bee159e4106a301eb56ca1ec9d`.

The old feature's `graph.hpp` blob is
`e52fa94a93875f11a179ced6a5fe9fbf1107b688`; this warehouse parent
carries reviewed but unmerged shortest-path weight/overflow APIs. The
two-edge header uses the now-durable Bridges query plus public
`Graph.nodes()`/`Graph.neighbors()` and does not replay old iterator, Euler,
or other ancestor algorithms. The BUILD integration appends four focused
commands to the warehouse suite; live main still has only the original graph
BUILD lane. Main advanced from `69568569604790e77503c4393a823fc92236d17a`
to as-of `111acb15583d713d34f24a39a02297702f9fa9c3` with the C++ graph
package, DT00, this receipt, and data-structures backlog path blobs unchanged.

Two nodes share a returned component exactly when they are connected in the
original graph and remain connected after every individual edge deletion.
The implementation removes all Bridges and traverses the remaining graph.
It returns sorted components and sorted nodes within each component; isolates
and loop-only nodes are singletons, weights are ignored, and Graph has no
parallel-edge representation.

## Independent bounded checks

For every loop-inclusive topology with one through five nodes in both graph
representations, an independent pairwise oracle rebuilds adjacency and checks
original connectivity and connectivity after removing each edge individually.
It does not call production Bridges. There are `2 + 8 + 64 + 1,024 + 32,768 =
33,866` masks per representation. The suite also checks 512 seeded six-
through eighteen-node graphs per representation (seed `0x2E2C0A11`), sorted
output and complete node coverage, a 30,000-node adjacency-list path that
returns 30,000 singletons, and explicit cycle/tail/loop/isolate/disconnected
cases.

The byte model independently labels components after each single-edge
removal and intersects pair relations. It constructs both representations;
GCC AddressSanitizer and UndefinedBehaviorSanitizer replay 20,000 generated
inputs with seed `0x2E2C0A11`. The copied-header consumer checks both public
representations without the package include path. Actual copied-header
mutants that merge across Bridges or split a cycle must be rejected. These
finite checks are bounded evidence, not a proof; SAT/SMT was not run.

## Gates and limits

GCC 14.2.0 `CXX=g++-14 bash -e ./BUILD` passed on this stack: 105,452 base
graph, 655,488 shortest-path, 206,329 vertex, 204,787 edge, 585,865 BCC,
344,993 Bridges, and 705,729 two-edge-component checks all reported zero
failures. The copied-header consumer passed; both actual merge/split mutants
were rejected; 20,000 two-edge byte inputs passed under GCC AddressSanitizer
and UndefinedBehaviorSanitizer with seed `0x2E2C0A11`. Inherited replay lanes
also passed. Independent correctness and CI-S19 security review passed on the
staged source and bounded evidence. The warehouse finishing commit records
the exact reviewed tree.
Clang and native Windows were not run; BUILD_windows is command-order
integration only. This adds files inside the existing C++ graph package, not
a new package root. Hosted CI, merge, and publication are not claimed.
