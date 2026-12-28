# Go graph iterative cycle traversal verification

## Contract and change

`HasCycle` returns whether an undirected simple graph contains a cycle. Any
self-loop is a cycle; an empty-string node label is valid. The former DFS used
recursive calls after the earlier parent-presence repair. It now uses an
explicit stack of frames retaining node, parent, parent-presence flag, sorted
neighbor snapshot and cursor. Nodes become visited when pushed. A visited
neighbor indicates a cycle unless it is the actual parent; this includes a
root self-loop. No public API, result order or graph storage is changed.

The traversal consumes heap-backed frame storage instead of Go call-stack
space proportional to graph depth. A dense graph can require O(V+E) stored
neighbor snapshots along the active DFS path; this change does not provide an
arbitrary-size memory guarantee.

## Independent bounded checks

- A 100,000-node adjacency-list path with an isolate has no cycle; adding an
  edge between its endpoints creates one, and removing that edge restores the
  acyclic result. List construction uses one `AddEdge` per path edge, avoiding
  a quadratic adjacency matrix fixture. Both representations separately
  check disconnected paths, an empty-label parent and a loop in another
  component.
- The existing independent raw-edge DSU model exhausts all `2^15 = 32,768`
  loop-inclusive five-node topologies under both representations and both
  forward/reverse insertion orders: 131,072 comparisons. Label zero is `""`.
  It does not use `Graph.Neighbors` or DFS to derive expected cycle results.
- The existing fixed-seed `0xC1C1E` suite checks 512 histories of 24 edge
  toggles on 1–8 nodes under both representations and insertion orders:
  49,152 further raw-model comparisons.
- The existing `FuzzHasCycleRawDSU` target maps a byte to 0–8 nodes, up to
  36 upper-triangle bytes to loops/edges, and the first post-edge byte to
  insertion order. Missing bytes mean absent edges and later bytes are
  ignored. Go's fuzz corpus replays input bytes. `BUILD` runs 3,000
  executions of this target.
- A separate external module imports the public package, checks empty-label
  parent and loop behavior in list/matrix graphs, and traverses a 12,000-node
  list path. This confirms local module consumption, not registry publication.

Cycle existence can be encoded as a bounded SAT reachability condition, but
the finite K5 graph space is exhaustively checked against an independent DSU
criterion. No SAT solver, unbounded correctness proof, publication or hosted
CI result is claimed.

## Source and gates

The source parent is durable
`warehouse/go-graph-mst-weight-precondition@cd80b37fe326208404d627162ef8d9cb78497515`.
At selection `origin/main` was
`946f79d79f671735706019046222870deae464d0`; changes since the
Eulerian stack's main base `9857662fe4b713f91722b895ace96b5605c09168`
were disjoint from this item's graph package, DT00 and data backlog paths.
Official Go 1.26.1 was provisioned task-locally in `/dev/shm`. The full package `BUILD` passed vet, build, race-enabled tests with
96.5% statement coverage, and every declared count-bounded native fuzz
campaign, including the 3,000-execution cycle target. The
external consumer printed `adjacency_list passed`, `adjacency_matrix passed`
and `deep path passed`. The CI-S19 finishing commit records independent
exact-tree correctness and security review.
