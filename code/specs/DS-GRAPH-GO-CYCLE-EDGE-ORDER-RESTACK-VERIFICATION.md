# Go graph empty-label cycle fix on edge-order stack

## Source and contract

This restack applies the reviewed empty-label cycle fix from
`warehouse/go-graph-cycle-empty-label@f8df1e7600ee8e91ae9e47627c35176fc78cf09a`
on top of durable Eulerian edge-order
`warehouse/go-graph-eulerian-edge-order-restack@a858734dca85d52c8aa2ebcb286e9cafbb8e7fd2`.
Main was `466d81d8cd033a57afad711bd3c98a837e942e37` at selection.
The parent `algorithms.go` blob `1e694ae39f9c86a0b367ea7e826bf57345fe4c4a`
exactly matches the old cycle branch's parent, and the restored reviewed
cycle blob is `8df3725123d615cfeeaf7f1c93d76a2cf4711002`.
The reviewed cycle test/fuzz blobs are
`3c9181098001dabd1915594f86e967e2404e02ad` and
`77c10fc9ce52ab96c09f5ef49c8ad124ab1cd546`. The parent finite and
nonfinite edge-order `graph.go` blob
`37314e7ccc194854087fc8cc9c664c43b115e1eb` was not replaced.
EulerianTrail, Bridges and ArticulationPoints remain in the matching
`algorithms.go` base.

`HasCycle` uses DFS on an undirected simple graph. Any self-loop is a cycle,
including one at the valid empty-string node label. The old root-parent
sentinel was also `""`, so that self-loop was mistaken for a parent edge.
The fix carries explicit parent presence; the root has no parent, while a
child reached from `""` has a real parent with that label. The public
interface and weight semantics stay the same. Deep recursive traversal is
a separate robustness follow-up, not solved here.

## Independent bounded evidence

- Both representations check empty and isolated graphs, an empty-label
  parent edge, a path, an empty-label self-loop, and a triangle with
  zero/default, negative and nonfinite stored weights. An independent raw
  DSU oracle separately recognizes a one-node self-loop.
- The raw Boolean edge table oracle immediately treats a loop as cyclic;
  otherwise it reports a cycle when unioning two vertices already in the
  same set. It never calls `Graph.Neighbors`, `HasCycle` or DFS state.
- All `2^15 = 32,768` loop-inclusive five-node topologies are checked for
  both representations and forward/reverse node and edge insertion:
  131,072 model comparisons. Label zero is `""`.
- Fixed seed `0xC1C1E` drives 512 histories of 24 edge toggles on 1–8 nodes,
  each under both representations and insertion orders: 49,152 additional
  model comparisons.
- Native `FuzzHasCycleRawDSU` bounds input to 0–8 nodes with up to 36
  upper-triangle bytes for loops/edges; the first post-edge byte chooses
  insertion order. Missing bytes mean absent edges and trailing bytes are
  ignored. Inputs replay from Go's fuzz corpus. BUILD runs 3,000 executions.
- A separate external Go module imports the package through a local
  `replace` and checks an empty-label parent edge and empty-label self-loop
  in both representations with NaN/infinite stored weights. This tests local
  consumption, not registry publication.

A bounded SAT encoding could also express cycle existence, but the K5
Boolean topology space is fully enumerated against independent DSU logic.
No solver, arbitrary-size proof, hosted CI or publication is claimed.

## Local gates

Official Go 1.26.1 was provisioned task-locally in `/dev/shm`. Focused
K5/seeded tests, the 3,000-execution native cycle fuzz target and the
external consumer passed. The full package `BUILD` passed vet, build, race-enabled tests with
96.1% statement coverage, and every declared count-bounded native fuzz
campaign, including cycle 3,000x and the finite/nonfinite edge-order lanes.
The `d6cee914..466d81d8` main advance changed none of the graph package,
DT00, data backlog or this receipt paths. The CI-S19 finishing commit records independent
exact-tree correctness and security review.
