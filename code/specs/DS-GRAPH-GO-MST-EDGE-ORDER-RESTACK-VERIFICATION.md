# Go MST finite-weight precondition on the edge-order stack

## Source and contract

This restack applies only the reviewed MST delta from
`warehouse/go-graph-mst-weight-precondition@cd80b37fe326208404d627162ef8d9cb78497515`
on top of final durable current-main cycle stack
`warehouse/go-graph-cycle-latest-main@6fc47135fed59825cfab4c46ae5ce45bfd678516`.
The earlier reviewed edge-order restack was
`warehouse/go-graph-mst-edge-order-restack@a7d4a3b5f5d7e401d9d423d5cb26594e32445f14`.
Main was `d38f7bc7bf68b6f68958d6b90a8d6804d52ff0a8` at selection;
`76d42f0b53e775d20680b85619aabc2d3f9aebf8..d38f7bc7bf68b6f68958d6b90a8d6804d52ff0a8`
changes none of this item's graph package, DT00, backlog or receipt paths.
The parent `algorithms.go` blob `8df3725123d615cfeeaf7f1c93d76a2cf4711002`
exactly matched the old MST branch's parent. The restored reviewed MST
`algorithms.go`, test and fuzz blobs are respectively
`e077716f81a407116562eba9eb45353cc7115a53`,
`b80d6ba0d9babe10534d02492fc444d1afcfe7ca` and
`8cca23baf6422b8f94ba97cfd6722da4d414968e`. The finite/nonfinite
edge-order `graph.go` blob `37314e7ccc194854087fc8cc9c664c43b115e1eb`
was not replaced. Bridges, ArticulationPoints, EulerianTrail and the
empty-label cycle fix remain in the matching algorithms base.
An inherited MSF comment still says `Graph.Edges()` can return
representation-specific endpoint orientation. The final finite parity
source canonicalizes endpoints; this comment is a separate documentation
cleanup logged in the backlog, not an MST behavior change.

`MinimumSpanningTree` checks every stored weight is finite before its
zero/singleton shortcut, connectivity check or `Graph.Edges()` weight sort.
NaN and either infinity fail even on a singleton loop, disconnected edge,
or unselected loop; finite negative weights remain valid. The forest uses
the same raw representation-storage validator without changing its
existing behavior or message. This prevents NaN from subverting edge sort
preconditions. Valid empty/singleton graphs still return an empty tree;
valid disconnected graphs still return an error.

## Independent bounded evidence

- Both representations check NaN, positive infinity and negative infinity
  in singleton-loop, connected-unselected-loop and disconnected-edge shapes:
  18 precedence controls. A separate external Go module checks a NaN loop,
  finite negative edge and invalid-weight precedence on disconnected input
  through the public API for both representations.
- The independent finite oracle stores `{absent, -2, 1, 4}` states in a raw
  integer table. It enumerates all `n-1` edge subsets, rejects loops, builds
  its own Boolean adjacency map, tests connectivity by BFS, and minimizes
  total. It does not call `Graph.Edges`, the production sorter or DSU.
- All `4^6 = 4,096` three-node loop-inclusive assignments run under both
  representations and forward/reverse insertion: 16,384 oracle comparisons.
  Selected edges must match raw table identity/weight, be distinct nonloops,
  number `n-1`, and have the independent minimum total.
- Fixed seed `0x5A7E` drives 512 histories of 12 updates on two through four
  nodes under both representations and insertion orders: 24,576 further
  oracle comparisons.
- Native `FuzzMinimumSpanningTreeFiniteSubsetOracle` bounds input to zero
  through four nodes, up to ten upper-triangle bytes selecting `{absent, -2, 1, 4}`,
  and one insertion-order byte. Missing bytes mean absent edges; trailing
  bytes are ignored. Go's fuzz corpus replays inputs. BUILD requests at
  least 3,000 executions.

A SAT encoding could choose bounded tree edges and constrain connectivity,
but the small candidate-subset domain is directly enumerated. No solver,
arbitrary-size proof, hosted CI or registry-publication claim is made.

## Local gates

Official Go 1.26.1 was provisioned task-locally in `/dev/shm`. Focused
K3/seeded/precedence checks, >=3,000 native MST fuzz executions and the
external consumer passed. The full package `BUILD` passed vet, build, race-enabled tests at
96.3% statement coverage, and every declared count-bounded native fuzz
campaign, including the MST target at 3,000 executions and both finite/
nonfinite edge-order targets. These are local source gates, not a hosted CI
claim. Independent correctness and security review passed for the staged
source and verification evidence; the CI-S19 finishing commit identifies
the final reviewed tree.
