# DT00X: C++ graph cycle walk without recursive call-depth dependence

## Source and migration boundary

This integration item begins at the independently verified selector parent
`warehouse/neural-conformance-direct-inputs-main@725a41fe0996896c33eab1ece20c3272a2b92a97`.
Fresh main is `db1b261680890da766d24d6f64f24368b2bcfba0`; its later changes
do not overlap the C++ graph, specification, or changelog migration scope.
The parent header and BUILD blobs match the historical reviewed C++ cycle
base at `main@12beaec34135981f9abe75526a0cd84ce8edea12`. The header `code/packages/cpp/graph/include/graph.hpp@e52fa94a` implements
`has_cycle` with recursive `detail::cycle_visit` around lines 691–713. The
package BUILD and BUILD_windows blobs are `8f4d94d9` and `a1c48982`;
`CHANGELOG.md@8662f1bf` is still monolithic. The existing C++ graph iterator
warehouse branch is separate and must not be transplanted. Before the feature
commit, migrate the existing monolith to ranked `CHANGELOG.d` with the
repository doc-shard CLI in its own byte-exact reviewed commit. Add the cycle
entry only in a later ranked feature shard; do not append to the monolith or
commit a rendered view.

## Algorithm contract

Keep the public `bool has_cycle(const Graph&)` interface and undirected
semantics for both `Repr::AdjacencyList` and `Repr::AdjacencyMatrix`. Replace
only the recursive cycle walker with an explicit stack of frames containing
`node`, optional `parent`, an owned ordered neighbor list, and the next
neighbor index. Mark a node visited when its frame is pushed. Advancing a
frame must inspect each neighbor in the same order as the old call, push a
new frame for an unvisited neighbor, report a cycle for a visited neighbor
other than that frame's parent, and pop when all neighbors are exhausted.
The root has no parent. Thus a self-loop is a cycle; a two-node undirected
edge is not; a triangle or a cycle in a disconnected component is a cycle.
Duplicate undirected adjacency must not be mistaken for a second edge.
No graph mutation or public API change is permitted. The call should use
O(V+E) explicit heap storage and avoid recursive C++ call depth; matrix
representation's underlying neighbor lookup cost is unchanged.

## Verification contract

- Direct tests cover empty graph, one isolate, self-loop, two-node edge,
  path, triangle, disconnected cyclic component, deletion/re-addition, and
  both representations. A list-only path with tens of thousands of vertices
  exercises depth safety without allocating an O(V²) matrix.
- An independent disjoint-set oracle built from generated canonical edge
  pairs (including loops) must compare finite edge-subset states for both
  representations and registration orders. Deterministic seeded mutation
  histories and a replayable fuzz corpus must use that oracle, with an
  executed wrong-cycle/skip negative through the same acceptance predicate.
- A separate bounded old-source negative should demonstrate that the
  recursive predecessor fails on a sufficiently deep list path under a
  controlled small process stack, while the new source passes. Keep that
  probe out of the normal test process; state the stack limit and platform.
- Run the package Linux BUILD (including GCC and Clang when available),
  focused tests, a copied-header external C++17 consumer, and an available
  AddressSanitizer/UndefinedBehaviorSanitizer lane with bounded claims.
  BUILD_windows is a recipe review unless executed on Windows. Verify the
  byte-exact changelog migration and new shard with scoped/global compiled
  doc-shard checks, then CI-S20, boundary and corpus gates on the exact
  complete tree. Run normal validated feature-only and combined-main plans;
  require NN49 false on the C++ graph-only feature diff while the graph BUILD
  and C harness prerequisite stay scheduled. The combined selector-self diff
  selects all special jobs once. Record plan flags separately from executed
  jobs.

A finite SAT encoding of bounded edge presence, union-find connectivity and
cycle result is feasible; it would not prove arbitrary depth safety. No SAT
solver or general proof is claimed without an actual independent run. Local
checks do not establish hosted CI, a PR, publication or merge. This stacked
branch is warehouse-only until the selector parent has merged, the branch has
been restacked on its squash, and release coordination allows a separate
queued C++ PR. Do not enqueue a combined selector-and-C++ PR.
