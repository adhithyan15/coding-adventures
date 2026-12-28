# Go cycle iterative depth on the edge-order stack

## Source and contract

This restack applies only the reviewed iterative-depth delta from
`warehouse/go-graph-cycle-iterative-depth@5d4fd7af3f1ab10d3f239463d12786962cd31699`
on top of final durable current-main MST stack
`warehouse/go-graph-mst-latest-main@ad73e4c85dc0a1b780a3682b7adbffda3163975c`.
The earlier reviewed edge-order depth restack was
`warehouse/go-graph-cycle-depth-edge-order-restack@d7fb37a5872011a97aa79469b3141aa7dc8591b8`.
Main was `d38f7bc7bf68b6f68958d6b90a8d6804d52ff0a8` at selection;
`76d42f0b53e775d20680b85619aabc2d3f9aebf8..d38f7bc7bf68b6f68958d6b90a8d6804d52ff0a8`
changes none of this item's graph package, DT00, backlog or receipt paths.
The parent `algorithms.go` blob `e077716f81a407116562eba9eb45353cc7115a53`
exactly matched the old depth branch's MST parent. The restored reviewed
iterative `algorithms.go` blob is
`74bb854b45cad98521fb83a033f5665b7091e5af` and the 100,000-node
test blob is `5f6b3b9a538a8941937d2c9924fab10a780318d8`.
The finite/nonfinite edge-order `graph.go` blob
`37314e7ccc194854087fc8cc9c664c43b115e1eb` was not replaced.
The MST finite precondition, EulerianTrail, Bridges, ArticulationPoints and
empty-label cycle semantics remain in the matching algorithms base.

`HasCycle` uses explicit DFS frames containing node, parent label, parent
presence, sorted neighbor snapshot and cursor. It marks a node visited when
pushed, advances the current cursor before descent, and treats a visited
neighbor as a cycle unless it is the actual parent. A root self-loop and an
empty-string label remain valid. The frame stack uses heap-backed storage
rather than Go recursion proportional to graph depth. Dense active paths
can still store O(V+E) neighbor snapshots; this change provides no general
memory guarantee.

## Independent bounded evidence

- A 100,000-node adjacency-list path with an isolate has no cycle; closing
  its endpoints creates one, and removing the closing edge restores the
  acyclic result. Construction performs one `AddEdge` per path edge and
  avoids a quadratic matrix fixture. Both representations separately check
  disconnected paths, an empty-label parent and a loop in another component.
- The existing raw-edge DSU oracle enumerates all `2^15 = 32,768`
  loop-inclusive K5 topologies under both representations and both
  forward/reverse insertion orders: 131,072 comparisons. Label zero is `""`.
  The oracle does not use `Graph.Neighbors` or production DFS.
- Fixed seed `0xC1C1E` checks 512 histories of 24 edge toggles on 1–8 nodes
  under both representations and insertion orders: 49,152 additional
  raw-model comparisons.
- Existing `FuzzHasCycleRawDSU` bounds byte input to 0–8 nodes, up to 36
  upper-triangle loop/edge bytes, and one insertion-order byte. Missing
  bytes mean absent edges, and later bytes are ignored. Go's fuzz corpus
  replays inputs. BUILD requests at least 3,000 executions.
- A separate external Go module imports the public package with a local
  `replace`, checks empty-label parent/loop behavior on list and matrix,
  and traverses a 12,000-node list path. This is local consumer evidence,
  not registry publication.

A bounded SAT reachability condition is possible, but K5 is exhaustively
checked with an independent DSU criterion. No solver, arbitrary-size proof,
hosted CI or publication is claimed.

## Local gates

Official Go 1.26.1 was provisioned task-locally in `/dev/shm`. Focused
100,000-node and raw-model tests, at least 3,000 native cycle fuzz
executions, and the external consumer passed. The full package `BUILD` passed vet, build, race-enabled tests at
96.4% statement coverage, and every declared native fuzz campaign,
including the cycle target at 3,000 executions and both edge-order lanes.
These are local source gates, not a hosted CI claim. Independent correctness
and security review passed for the staged source and verification evidence;
the CI-S19 finishing commit identifies the final reviewed tree.
