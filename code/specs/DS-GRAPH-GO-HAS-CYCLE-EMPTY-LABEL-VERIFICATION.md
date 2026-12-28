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

The source parent is final durable
`warehouse/go-graph-eulerian-latest-main@4f7aa4cdb4d1d8a86820dd9c69f65000952e9052`.
This restacks only the reviewed delta from
`warehouse/go-graph-cycle-empty-label@f8df1e7600ee8e91ae9e47627c35176fc78cf09a`.
The parent `algorithms.go` blob is `1e694ae39f9c86a0b367ea7e826bf57345fe4c4a`,
matching the old cycle branch's source parent. The resulting algorithm, test
and fuzz blobs are `8df3725123d615cfeeaf7f1c93d76a2cf4711002`,
`3c9181098001dabd1915594f86e967e2404e02ad` and
`77c10fc9ce52ab96c09f5ef49c8ad124ab1cd546`. The parent bitwise
`graph.go` blob `37314e7ccc194854087fc8cc9c664c43b115e1eb` is unchanged;
EulerianTrail, Bridges and ArticulationPoints remain in `algorithms.go`.
Main was `6cd9ec44b0b1a926e19f1cdf8af921a65f68ac3a` at selection;
`76d42f0b53e775d20680b85619aabc2d3f9aebf8..6cd9ec44b0b1a926e19f1cdf8af921a65f68ac3a`
changed none of this item's graph package, DT00, backlog or receipt paths.
The later `6cd9ec44b0b1a926e19f1cdf8af921a65f68ac3a..349190c3196c5d9d337e637eb85f98859d2e9960`
advance also changes only Rust dependency-closure script/receipt paths,
disjoint from this item.
Official Go 1.26.1 was provisioned task-locally in `/dev/shm`.

The full package `BUILD` passed with task-local Go 1.26.1: vet, race-enabled
tests at 96.1% statement coverage, build, and all declared count-bounded
native fuzz campaigns, including 3,000 executions of the new cycle target.
The separate consumer printed `adjacency_list passed` and
`adjacency_matrix passed`. Independent correctness and security review
passed for the staged source and verification evidence; the CI-S19 finishing
commit identifies the final reviewed tree.
