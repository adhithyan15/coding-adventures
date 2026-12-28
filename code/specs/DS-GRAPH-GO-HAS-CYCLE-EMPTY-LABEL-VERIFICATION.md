# Go graph empty-label cycle verification

## Contract and fix

`HasCycle` detects cycles in an undirected simple graph. A self-loop counts as
one cycle, including one on the empty-string node label. The previous DFS
used `""` as the root-parent sentinel, so it mistook that loop for the parent
edge. DFS now carries explicit `hasParent` state. A root has no parent; a
visited child reached through the empty-string node has a real parent with
that label. No public API or weight semantics changed.

## Independent bounded checks

- Unit controls distinguish empty/isolated, an empty-label parent edge, an
  ordinary path, an empty-label self-loop, and a triangle for both list and
  matrix representations, with zero/default, negative and non-finite stored
  weights. The raw oracle separately recognizes a one-node loop.
- The expected result uses only raw Boolean edge bits. A loop immediately
  means cycle; for each non-loop edge, an independently implemented disjoint
  set reports a cycle when its endpoints already share a root. It never uses
  `Graph.Neighbors`, `HasCycle`, or DFS state.
- All `2^15 = 32,768` loop-inclusive topologies on five labeled nodes are
  checked under both representations and forward/reversed node and edge
  insertion: 131,072 model comparisons. Label zero is `""` throughout.
- Fixed seed `0xC1C1E` drives 512 histories of 24 edge toggles on 1–8 nodes.
  Each step is compared with the raw DSU result under both representations
  and insertion orders: 49,152 further model comparisons.
- Native Go fuzz input uses byte zero modulo nine for 0–8 nodes. Up to 36
  subsequent upper-triangle bytes select loops and ordinary edges. The first
  post-edge byte selects insertion order; missing bytes mean absent edges
  and later bytes are ignored. Failures report original input bytes in hex
  for replay. `BUILD` runs 3,000 executions of `FuzzHasCycleRawDSU`.
- A separate Go module imports the package with a local `replace`, rejects
  a false cycle from an empty-label parent edge and detects an empty-label
  self-loop for both representations. This is public API consumer evidence,
  not registry publication.

A SAT formulation can encode a bounded path back to a vertex, but the finite
K5 Boolean topology space is exhaustively enumerated with a separate DSU
model. No solver or unbounded formal proof is claimed. A local pass does not
imply hosted CI success.

## Source and local gates

The source parent is durable `warehouse/go-graph-eulerian-trail@a3a3b15ce744df0ede3cf6259f734feabe4cdcff` (whose own main base was
`9857662fe4b713f91722b895ace96b5605c09168`). Main was
`5251b15e326050a9f1cb209f6bdca833c120ed01` at item selection; this
stacked fix relies on the reviewed Eulerian branch and must be released in
order. Official Go 1.26.1 was provisioned task-locally in `/dev/shm`.

The full package `BUILD` passed with task-local Go 1.26.1: vet, race-enabled
tests at 96.1% statement coverage, build, and all declared count-bounded
native fuzz campaigns, including 3,000 executions of the new cycle target.
The separate consumer printed `adjacency_list passed` and
`adjacency_matrix passed`. The CI-S19 finishing commit records independent
exact-tree correctness and security review.
