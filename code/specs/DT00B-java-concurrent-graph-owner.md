# DT00B: Java synchronized undirected-graph owner

## Scope

`ConcurrentGraph` is an opt-in thread-safe owner around the mutable Java
`Graph`. It owns one private `Graph` instance and never returns that backing
instance. Existing `Graph` and its live lazy traversal iterators keep their
single-threaded contracts.

## Single-call behavior

Every public `ConcurrentGraph` operation that reads or changes graph state is
serialized by one private monitor. One owner call is atomic and linearizable.
Separate calls do not form a transaction, even when a caller observes the
result of one call and then makes another. Node, edge, neighbor, and property
reads return copies. Node, edge, and neighbor iterators traverse immutable list
snapshots made by their factory call; later owner mutations do not affect the
iterator.

Edge weights follow `Graph`: finite, nonnegative doubles, including zero and
`Double.MAX_VALUE`. Node and endpoint names must be non-null at the owner
boundary. A missing edge retains precedence over invalid weight metadata in
`setEdgeProperty`. Node and edge property-map inputs are copied before lock
acquisition. For the special edge `weight` property, `Number.doubleValue()` is
also evaluated outside the monitor. A map-copy or number-conversion failure
therefore occurs without a partial owner mutation.

## Snapshots and algorithms

`snapshot()` takes one complete copy of topology and property maps while
holding the monitor, then returns that distinct ordinary mutable `Graph` for
caller ownership. Traversals, shortest paths, connected-component queries,
connectivity checks, and minimum spanning forests similarly copy under the
monitor and compute from that detached graph after releasing the lock. Each
such call therefore observes one whole graph state; it does not block writers
for the duration of the algorithm.

The copy is shallow for arbitrary property values. The owner protects graph
structure and property-map membership, not objects stored as property values.
Callers must coordinate mutation/publication of those objects themselves.
This contract does not promise monitor fairness, lock-free reads, or atomicity
across multiple owner calls.

## Verification model

Tests cover copied maps, invalid-update atomicity, zero/max/self-loop metadata,
snapshot isolation, snapshot iterators, and owner algorithms. A bounded
history checker enumerates sequential orders for four overlapping owner calls
and requires each observed return value or missing-node result to match an
independent one-node model while respecting real-time precedence. A negative
control must reject a read that contradicts two completed preceding calls.
Seeded byte actions compare owner topology to an independent node/edge model.
The external-JAR consumer checks class provenance and invokes the owner and
snapshot algorithms using only the staged artifact.
