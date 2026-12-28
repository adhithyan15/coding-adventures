# Go minimum spanning tree finite weight verification

## Contract and implementation

`MinimumSpanningTree` requires every stored edge weight to be finite before
checking whether the graph has zero or one node, before checking connectivity,
and before `Graph.Edges()` sorts by weight. It rejects NaN and either infinity
on loops, disconnected components, and edges that a finite Kruskal traversal
would not select. Finite negative weights remain supported. A valid empty or
singleton graph still returns an empty tree; a valid disconnected graph still
returns an error. `MinimumSpanningForest` uses the same representation-storage
validator without changing its existing finite-weight behavior or error text.
The raw scan avoids relying on a NaN comparator to establish edge order.

## Independent bounded evidence

- Both representations test each of NaN, positive infinity and negative
  infinity on a singleton loop, an unselected loop in a connected graph, and
  a disconnected graph. These 18 precedence controls require a finite-weight
  error and an empty result. A separate module consumer verifies singleton
  NaN-loop rejection and valid finite-negative tree selection on both reps.
- The independent finite oracle stores edge states in a raw integer table.
  For each candidate `n-1` edge subset it rejects loops, builds its own
  Boolean adjacency table, checks connectivity by integer BFS and minimizes
  the total. It uses no `Graph.Edges`, production sort or production DSU.
- All `4^6 = 4,096` three-node loop-inclusive assignments from
  `{absent, -2, 1, 4}` are checked in both representations and both node/edge
  insertion orders: 16,384 oracle comparisons. Selected result edges must
  exist in the raw table, have matching weights, be distinct non-loops, number
  `n-1`, and have the independently minimal total.
- Fixed seed `0x5A7E` drives 512 histories of 12 edge-state updates each,
  on two through four nodes. Each step is checked under both representations
  and both insertion orders: 24,576 further oracle comparisons.
- Native Go fuzzing bounds the graph to zero through four nodes. Byte zero
  chooses node count, then up to ten upper-triangle bytes choose the four
  finite states; the first post-edge byte chooses insertion order. Missing
  bytes mean absent edges, trailing bytes are ignored. The raw input is
  replayable from Go's corpus. `BUILD` runs 3,000 executions of
  `FuzzMinimumSpanningTreeFiniteSubsetOracle`.

A bounded SAT encoding could choose tree-edge variables and constrain
connectivity, but the small candidate-subset domain is directly enumerated
with an independent oracle. No SAT solver, arbitrary-size proof, registry
publication, or hosted CI result is claimed.

## Source and gates

The source parent is durable
`warehouse/go-graph-cycle-empty-label@f8df1e7600ee8e91ae9e47627c35176fc78cf09a`;
main was `5251b15e326050a9f1cb209f6bdca833c120ed01` at selection.
Before delivery, main advanced to
`aeed441c60957e426ada5ecccace8d916e89d09c`; its six changed Warrant
grammar/fixture paths were disjoint from this item's package, DT00, backlog
and receipt paths. The stacked parent remains the source review base.
This stacked change must be released after its parent. Official Go 1.26.1
was provisioned task-locally in `/dev/shm`. The full package `BUILD` passed `go vet ./...`, `go build ./...`,
race-enabled tests at 96.4% statement coverage, and all declared
count-bounded native fuzz campaigns, including 3,000 executions of the
new MST target. The
separate external module consumer printed `adjacency_list passed` and
`adjacency_matrix passed`. The CI-S19 finishing commit records independent
exact-tree correctness and security review.
