# DT00R: Go graph snapshot neighbor iterator

## Source and scope

This bounded follow-up starts on independently verified
`warehouse/go-graph-nodes-iterator-main@8ba0320736e5d7d14b40319ff4dacfe1c5e2d500`,
after the separate P1 planning row `de38442b8c1d88703867e0e2b741532aaf6059bf`.
Fresh main was `d93943b19d2ac17868d326181dfe52893d71da02` at selection.
`graph.go` is blob `072f5f7f02636c1566eed3cbc567343cb478dad0`
in both main and this branch; `concurrent_graph.go` is branch blob
`5165c5fb61e38b7c37f1b49f54c68771715fdd3e` versus pre-iterator
main blob `f3c0257875f16843651408f895374e8a5053ce36`.
The existing `Graph.Neighbors(node)` sorts the returned labels in both
representations and returns nil plus `*NodeNotFoundError` for a missing node.
`GraphSnapshot.Neighbors` delegates to that method. Preserve all sequential
`Graph`, synchronized owner and existing iterator APIs.

## Contract

Add `GraphSnapshot.NeighborsIterator(node string) (*NodeIterator, error)`.
It calls the snapshot's `Neighbors(node)` once, before returning. A missing
node yields nil iterator and the same `*NodeNotFoundError`/message as
`Graph.Neighbors`; an existing node with no neighbors yields a non-nil empty
iterator. The iterator owns the detached sorted slice returned by that call,
so both adjacency representations use lexical neighbor order, independent of
matrix node registration. An empty-string neighbor is returned as `"", true`;
empty and exhausted iterators return `"", false` repeatedly. Self-loops
appear once. An edge added with input weight zero follows ordinary Graph's
normalization to weight one and remains a neighbor.

Each call creates an independent cursor. Copying a `NodeIterator` value copies
its current cursor position and subsequent advances are independent. Early
stop needs no cleanup. Mutating the live `ConcurrentGraph` after a snapshot,
including edge/node deletion and re-addition, cannot change that snapshot's
iterator sequence. Mutating a caller-owned slice returned by a separate
snapshot read cannot change an iterator. Advancing the same iterator pointer
concurrently is unsupported; distinct iterator handles may run concurrently.
The zero value of `GraphSnapshot` remains invalid and nil receiver behavior
is outside this addition.

## Verification and limits

- Unit cases cover both representations, empty graph, missing versus isolated
  node, empty/NUL/non-ASCII labels, sorted order, self-loop, normalized zero
  weight, deletion/re-addition, repeated exhaustion, early stop, copied/fresh
  cursors and returned-slice alias resistance. A separate ordered-adjacency
  model maintains node and edge state without calling graph neighbor methods;
  derive expected lexical neighbors from that model. Enumerate finite small
  node/edge states, run fixed seeded operation histories and checked-in
  replayable fuzz bytes. Feed skipped-neighbor and post-mutation stale-read
  outcomes through the same model predicate as positive cases.
- Use real goroutines to traverse distinct iterators of a prior detached
  snapshot while the owner changes, then check a post-write snapshot after
  writer response. Record a bounded response-before-invocation history and
  reject an impossible/stale result through the model. Do not concurrently
  advance one iterator pointer. Build a strict external Go module consumer
  through a local module replacement.
- Run package `go vet`, full Linux `BUILD`, prescribed coverage/fuzz, global
  sharded-doc/CI-S20/boundary/corpus checks and normal validated full-tree Go
  plans. Review `BUILD_windows` text on Linux; claim native Windows execution
  only if it actually occurs. Apply CI-S19 exact-history/trigger/open-PR gates
  and independent exact staged/remote review before warehouse upload. A finite
  SAT encoding of graph presence and cursor transitions is feasible; record
  whether a solver ran. Finite histories and race-enabled schedules do not
  prove arbitrary scheduling, fairness, hardware cache behavior, or safety of
  concurrent `Next` on one iterator handle.
