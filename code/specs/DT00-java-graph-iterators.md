# DT00: Java graph traversal iterators

## Scope

Add lazy `Traversals.breadthFirstIterator` and
`Traversals.depthFirstIterator` factories over `TraversalGraph`. The current
Java `Graph` has one adjacency-list representation. Existing eager traversal
methods remain unchanged.

## Iterator contract

Factories validate `startNode` immediately, using the existing
`NodeNotFoundError`. A returned iterator has independent traversal state; call
the factory again to restart. The first `hasNext()` can report the start node
without reading neighbors, and the first `next()` returns it without
expansion. `hasNext()` may expand the previously returned node to find the
next value. Mutations made before that expansion are visible. Once `hasNext()`
has cached a candidate, later graph mutations do not change it unless that
candidate is removed before `next()`, in which case it is skipped. Removing
the current node before its pending expansion suppresses that expansion.

`hasNext()` is idempotent while a candidate remains available. `next()` works
without a preceding `hasNext()`, and throws `NoSuchElementException` after
exhaustion. An iterator stopped after `next()` does no later expansion unless
the caller requests another value or calls `hasNext()`. Iterators are live,
sequential views, not topology snapshots; concurrent mutation/thread safety is
outside the contract.

For an unchanged graph, output order matches eager BFS/DFS exactly, including
insertion-ordered neighbors, cycles, and self-loops. BFS marks nodes when
queued; DFS marks when popped and pushes neighbors in reverse order.

## Verification model

The independent oracle stores ordered undirected edges and derives neighbor
order from edge insertion. It exhausts loop-inclusive simple graphs with zero
through three labels (75 topologies, 210 present roots, and 420 BFS/DFS
observations). Deterministic byte histories exercise add/remove node/edge and
compare public traversal results to the model with seed/step/byte diagnostics.
These are bounded semantic model checks; they do not claim native fuzz
coverage or SAT proof.

The package BUILD was run with Temurin 21.0.13.1+2 (Adoptium API archive
SHA-256 `bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e`)
and Gradle 8.14.3 (official distribution SHA-256
`bd71102213493060956ec229d946beee57158dbd89d0e62b91bca0fa2c5f3531`).
The staged consumer uses only the locally built JAR and JDK; this is not a
published artifact or native Windows validation.
