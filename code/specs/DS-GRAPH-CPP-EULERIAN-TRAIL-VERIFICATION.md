# C++ graph Eulerian trail verification

## Scope and base

This C++17 addition exposes `ca::graph::eulerian_trail(const Graph&)` as a
header-only optional node sequence. It is stacked on reviewed bipartite branch
`340c63cff6ca8973126bc10b591e59ce90eac62c`, rooted at exact main
`40bd392b4f67fb31944404b062a1cf8d62d88a33`. Live main later advanced to `8ea6c2b701c9d992b8a6cbfdd11756231069beba` and
then `d003dc92549a7cffe21e8d4f7d66ed39441020f6` (parent
`50432c86e757090010d9b7e445b38d3a7c81e486`). Both advancement commits have
empty changed-path intersections with `code/packages/cpp/graph/**`,
`code/specs/DT00-graph.md`, and `code/specs/data-structures-backlog.md`.

An edge-free graph returns an engaged empty vector, even with isolates. When
edges exist, isolated vertices are ignored for connectivity. A route exists
exactly when all edge-bearing vertices are in one component and there are zero
or two odd-degree vertices. Loops contribute two to degree and are traversed
once. Edge weights are ignored; `Graph` has no parallel-edge representation.

## Independent models and bounded coverage

For each loop-inclusive topology with 1–5 nodes in both representations, a
separate edge-ID backtracking oracle enumerates candidate unused-edge walks and
checks whether all edges can be consumed. The mask counts are
`2 + 8 + 64 + 1,024 + 32,768 = 33,866` per representation. Every returned route
is separately checked to have `E+1` nodes and consume each graph edge once.
The suite also compares 512 seeded 6–18 node graphs per representation to an
independent degree/connectivity theorem oracle (seed `0x0E017A11`). Explicit
cases cover an edge-free graph with an isolate, a loop, a path, a cycle,
disconnected edge-bearing components with an isolate, negative weight, and
infinite weight. A 30,000-node path checks iterative traversal depth.

The byte-driven model constructs list and matrix graphs from each input and
compares existence to the independent degree/connectivity oracle, then checks
all returned edges. GCC ASan/UBSan ran 20,000 generated inputs of 1–128 bytes
with seed `0x0E017A11`; all passed. The seed and index reproduce each input.
Two actual temporary copied-header mutants were rejected by the consumer: one
reported no trail for valid input, and one returned a truncated invalid route.
The consumer compiles only copied `graph.hpp` and `eulerian_trail.hpp` headers.

## Gates and limits

GCC 14.2.0 strict C++17 `sh BUILD` passed. The package reported 105,452 base
graph checks, 115,720 iterator checks, 344,993 Bridges checks, 137,529
articulation checks, 68,771 bipartite checks, and 145,045 Euler trail checks;
all reported zero failures. The copied-header consumer passed, the 20,000-input
ASan/UBSan campaign passed, and both temporary mutants were rejected.

`CI=true sh BUILD` could not run a compiler matrix because `clang++` is not
installed in this environment; this is an environment limitation, not a
claimed Clang or hosted-CI result. Native Windows was not run. The iterative
Hierholzer state uses O(V+E) auxiliary storage after edge enumeration; edge
indexing uses `std::map`, sorted incidences add O(E log E) worst-case work, and
matrix edge enumeration scans O(V²) cells. Final candidate header SHA-256: `a5f2c1e48d51ce104775b86e41adc8be0b2a20df49d3bb7affa68bc18130e011`.
The package root exists on both the exact root base and latest main; this task
adds files inside that existing package only. The sparse task clone does not materialize `code/scripts/build_tool_conformance.py`,
so `sync-boundary --check` was not run. No new package root was added; the C++
graph package root already existed on the base. These bounded checks are not a
proof. SAT/SMT analysis was not performed or needed.
