# DT00U: Go graph snapshot weighted-neighbor iterator

## Source and scope

This bounded P1 item starts on independently verified
`warehouse/go-graph-edges-parity-neighbors-stack@9fc63e6da507ea731b08beed8786b15d24f4f129`,
after the separate planning commit `f52cc8e8b631973e0cc634490e2195b37bf535a4`.
Fresh main was `ee48691e18c34f8da1386fcf86b0e6460a726f5b` at selection.
The starting `concurrent_graph.go` blob is
`27b8cb05d8d1a58373d4f8fcde0bd8a995ca2d64`; `graph.go` is
`ed8a445b759b0e0bef1ceab7087cd97b85c29694`. Linux `BUILD` and
`BUILD_windows` share blob `b0363db45f99e82fb8fe717ce02609bc6aed9a0a`.
`GraphSnapshot.NeighborsWeighted(node)` already returns a detached map or a
`*NodeNotFoundError`; its list representation includes stored weighted edges,
and its matrix representation uses zero as the absent-edge sentinel. An input
edge weight of zero is normalized to one by `Graph.AddEdge`. Preserve all
existing sequential `Graph`, owner, snapshot and iterator APIs.

## Contract

Add an opt-in `GraphSnapshot.NeighborsWeightedIterator(node string)
(*WeightedNeighborIterator, error)`. Its `Next() (WeightedNeighbor, bool)`
returns an exported value with `Node string` and `Weight float64` fields. On
each construction, call the detached snapshot's `NeighborsWeighted(node)`
once, propagate a missing-node error with the same type, node and message,
and return nil iterator on error. For an existing isolated node return a
non-nil empty iterator. Copy map keys into an iterator-owned slice of values
sorted by Go lexical string order, independent of map iteration, graph
representation and matrix registration order. A self-loop appears once. An
empty-string neighbor remains distinguishable from exhaustion by the `bool`;
empty and exhausted iterators repeatedly return `WeightedNeighbor{}, false`.
Preserve the snapshot's stored weight without rounding or conversion. The
bounded model uses finite values; this addition makes no new non-finite
ordering or arithmetic promise.

Each construction owns its values and cursor. Fresh iterators from the same
snapshot advance independently, and copying an iterator value copies its
current cursor so later advances are independent. Early stop needs no cleanup.
Changing the live `ConcurrentGraph` after a snapshot, including deletion,
re-addition and weight changes, cannot alter an existing iterator. A caller's
mutation of a separate `NeighborsWeighted` result map cannot change it.
Advancing the same iterator pointer concurrently is unsupported; distinct
handles may be consumed concurrently. The zero value of `GraphSnapshot` is
already invalid; nil receiver behavior is outside this addition.

## Verification and limits

- Unit tests cover both representations, missing versus isolated node,
  lexical order across empty/NUL/non-ASCII labels, self-loop, normalized zero
  input, weight updates and deletion/re-addition, repeated exhaustion, early
  stop, copied/fresh cursors, map alias resistance and old-snapshot stability.
  An independent ordered weighted-adjacency model maintains state without
  calling graph neighbor methods. Enumerate bounded finite small-graph
  states, run fixed seeded operation histories and replayable fuzz bytes, and
  feed skipped-neighbor and post-write stale-weight outcomes through the same
  acceptance predicate used for positives.
- Launch distinct iterator readers and an owner writer with a ready barrier;
  verify the pre-write snapshot while the owner changes, then invoke a fresh
  snapshot read after the writer response. Record response-before-invocation
  order and reject an impossible stale result. A strict offline external Go
  module consumer exercises the public API and its error and detachment cases.
- Run package `go vet`, full Linux `BUILD` including race/coverage/fuzz,
  global compiled doc-shard/CI-S20/boundary/corpus checks and normal validated
  full-tree feature and combined plans. Review `BUILD_windows` text on Linux;
  claim native Windows execution only if it occurs. Run CI-S19 exact-history,
  private/trigger/open-PR gates and independent exact staged/remote review
  before warehouse upload. A finite SAT encoding of edge-presence, weight
  values and cursor transitions is feasible; record whether a solver ran.
  Finite model histories and race-enabled schedules do not prove all
  schedules, non-finite behavior, hardware cache effects or concurrent safety
  of `Next` on one handle. The branch remains stacked and release-pending until
  predecessor branches merge and it is restacked on current main.
