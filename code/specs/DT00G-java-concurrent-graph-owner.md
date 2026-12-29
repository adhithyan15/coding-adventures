# DT00G: Java synchronized graph owner

## Source pin and purpose

Build an opt-in `ConcurrentGraph` from
`warehouse/java-helper-release-edge-stack@97e96b94cbd08aa32a9d120765fef023e3bfe699`.
Its `Graph.java` blob is `3f8e8a27c1b7f82c1bd380e7542117f29c42fc23`
and its package-private `FrozenPropertyValues.java` blob is
`8d46c64774e74aecb7199b93e87f52c0f3fc0466`. `origin/main` was
`d93943b19d2ac17868d326181dfe52893d71da02` at restack selection.
The Graph and freeze-helper blobs are byte-identical to the reviewed historical
helper parent `3d3490da5412f016ae94eb843b2ed87e2c9cfe47`; current main
still lacks these source changes. Preserve ordinary
`Graph` and its public behavior. The historical concurrent candidate
`b4913a71b7539d2ce75109b210b06413653976e6` depends on iterator and
weighted-algorithm classes absent from this base and retains mutable nested
values; do not transplant it.

## Ownership and API

`ConcurrentGraph` owns a private `State` containing a monitor and one `Graph`.
Its default constructor creates a new state. `copyHandle()` returns a new
handle sharing exactly that state and monitor. No constructor accepts a caller
`Graph` or exposes the live one. A handle's `snapshot()` reconstructs and
returns an independent mutable `Graph`; subsequent changes to either graph
cannot alter the other's topology or outer property maps. Recursive property
values are frozen by DT00F before ingress, so nested values may be shared
between snapshots only because they are immutable.

Expose the base Graph's one-step node/edge operations, edge weight, graph/node/
edge property setters/getters/removers, `size`, `hasNode`, `hasEdge`, and owned
`nodes`, `neighbors`, and `edges` results. Convenience breadth/depth-first,
connected-component, and connectivity calls run on **one detached snapshot**
outside the monitor. Do not implement `TraversalGraph` on the live owner:
passing it to a multi-call traversal would otherwise observe several versions
of the state. No live iterator or mutable map escapes.

All node labels must be non-null `String` values; null raises
`IllegalArgumentException` before state access. Property keys may be null, as
in `Graph`. For a mutation with property input, first validate labels, then
freeze the entire property map or value via DT00F outside the monitor, then
check topology while holding the monitor. Invalid payload therefore wins over
a missing node/edge; after valid payload, missing topology raises the same
`NodeNotFoundError`/`EdgeNotFoundError` as `Graph`. A null property map means
an empty merge. Unsupported/cyclic/excessively deep or wide values raise
`IllegalArgumentException` before any owner mutation. The caller must not
concurrently mutate the input collection while it is frozen.

For `setEdgeProperty(..., "weight", value)`, accept only DT00F-supported
numeric scalar classes, convert to `double` before the monitor, and reject
null/other values with `IllegalArgumentException`. Retain `Graph`'s handling
of finite, infinite, and NaN double weights. All other property values use
DT00F's recursive value boundary. No user collection traversal, conversion,
hashing, equality, or callback runs under the monitor.

Each write reconstructs the current Graph under the monitor, applies exactly
one mutation to that temporary graph, and swaps the private reference only
after success. A thrown runtime exception leaves the previously published
graph reachable. Readers either use one synchronized read returning an owned
result or make a detached snapshot under the monitor and compute outside it.
This is a simple linearization point and a strong exception policy, at an
intentional O(V+E+P) copy cost per write or snapshot, where P is the total
number of outer property entries copied; frozen nested values are shared.
Input freezing has its own DT00F visit bound. This is not a fairness or
throughput claim. `OutOfMemoryError` recovery is outside the contract.

## Verification

- Assert `ConcurrentGraph` operations, two copied handles, graph/node/edge
  properties, self-loops, NUL-containing labels, zero/NaN/infinite weights,
  null-map/invalid-value/missing-topology precedence, and independent
  snapshots. A custom input map lets a distinct, pre-started worker announce
  readiness, then signals it to read the owner during map iteration and waits
  for completion with a bounded timeout. A same-thread callback is
  insufficient because Java monitors are reentrant. A deliberately lock-held
  reference harness must time out as a negative control; the owner ingress
  must complete. This is bounded evidence, not a scheduler proof. A private
  or package-test-only transaction probe performs a fixed temporary mutation
  and then throws before swap, proving the published state stays unchanged;
  it exposes no public or caller-supplied callback under the monitor.
- Compare bounded seeded operation histories and snapshots against a separate
  nested-map graph/property model, not against `Graph` or another owner.
  Persist seeds and failing action sequences. Execute a deliberately shallow
  property alias mutant and a skipped-write mutant that the model rejects.
  Replay a finite byte-derived action corpus as an additional fuzz input.
- Exercise actual OS threads: every worker reaches a shared start barrier,
  record invocation/response stamps, and check each short history against a
  serial model respecting real-time precedence. Include a staggered two-thread
  response-before-invocation schedule and an impossible recorded outcome
  negative control. Bounded schedules establish evidence, not race freedom or
  fairness for all Java executions.
- Run JDK 21 package BUILD and a strict external consumer compiling/running
  from a copied JAR. Check sharded changelog, current source boundary/corpus,
  normal validated full-tree CI selector plan, CI-S19 history scan, and
  independent exact staged/remote review. Record exact counts, seeds,
  artifacts, and resource limits. A finite SAT encoding of small graph states
  and serial order constraints is feasible; if run, record solver/bounds and
  negative control. SAT over that bound is not a proof of arbitrary Java
  scheduling or the JVM memory model.
