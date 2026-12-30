# DT00Y: Python ordinary Graph bridge completeness

## Source and delivery boundary

The source parent is `main@d7f6ebaa7dda51e9192b52fa1bb5d7011213bdae`.
`code/packages/python/graph/src/graph/algorithms.py` is blob `15761443`
and has no bridge query. `graph.py` is `1fb04c6d`: both representations
expose presence-aware `neighbors()`, including zero-weight edges and
self-loops. `__init__.py` is `36854d5f`; BUILD and BUILD_windows are
`07cfaedf` and `52d4486a`. The tracked monolithic CHANGELOG is blob
`c2f174ab`, SHA-256 `e4b23ba24d8113160639ddd3d19004f9d1a026d7994c137263d56033f5964493`.
There is no pre-existing `CHANGELOG.d` tree. Migrate the monolith with the
repository doc-shard tool in a separate commit, proving byte-exact render,
before adding a ranked feature shard. Preserve current-main shared metadata.

## Contract

Export `bridges(graph: Graph[T]) -> frozenset[frozenset[T]]` from the package.
Each inner frozenset contains the two endpoints of one undirected bridge;
its orientation is immaterial. The outer result is immutable and has no
promised iteration order. Distinct equality/hash-consistent nodes with equal
`repr()` remain distinct; node ordering and `Graph.edges()` tuple orientation
must not determine identity. A bridge is a non-loop edge whose deletion
increases the number of connected components. Self-loops never appear.
Empty, isolated, disconnected, and cycle-only graphs return the appropriate
empty or component-local result. Zero-weight edge presence counts exactly
like any other weight. The query does not mutate its Graph, and existing
sequential APIs retain their behavior.

Use an iterative Tarjan discovery/low-link walk over public graph nodes and
neighbors. Parent tracking must not use `None` as a sentinel because `None`
can be a legitimate hashable node. Return only an unordered endpoint set,
independent of traversal order. Expected work is O(V+E) for adjacency lists;
reading all matrix neighbors can take O(V²). Additional traversal storage is
O(V+E) in the conservative bound.

## Verification and limits

Test both representations with empty/isolate, path, triangle, cycle-with-tail,
self-loop, zero-weight, remove/re-add, and equal-`repr` distinct hashable
labels. Compare each output with an independent small-graph edge-deletion
component-count oracle that stores unordered identity-safe endpoints; do not
reuse the low-link condition in the oracle. Enumerate a finite edge-state
space and replay seeded bounded action histories. Exercise fabricated skipped
and stale results through the same acceptance predicate and an old-source
mutant where feasible. Run a deep list-chain case beyond normal Python
recursion depth, keeping matrix cases small. A strict noneditable installed
wheel consumer must import the public API and exercise both representations.

Run the package BUILD, available Ruff/mypy/coverage, compiled scoped/global
doc-shard checks, CI-S20, boundary/corpus, and normal validated feature-only
and current-main combined plans. BUILD_windows is a recipe check unless a
native Windows run is actually performed. Record actual executed tests and
special-job flags separately from planner selection. A finite model and
bounded histories are evidence, not an unbounded SAT proof; note SAT
feasibility without claiming a proof when no encoding is executed. Require
independent exact-tree/security review, CI-S19, warehouse remote verification,
and a one-row durable SHA pin. Keep PR/hosted CI/merge pending while the Java
edge queue occupies the coordinator slot.
