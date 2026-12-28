# Go graph Eulerian trail verification

## Contract and method

`EulerianTrail(*Graph) ([]string, bool)` returns a node sequence consuming
every undirected stored edge exactly once. A successful edge-free graph
returns an empty sequence with `true`; failure returns an empty sequence with
`false`. A loop contributes degree two and is consumed once. Isolates do not
interrupt a trail on the edge-bearing support; disconnected support or more
than two odd vertices fails. The smallest odd vertex (if two), otherwise the
smallest non-isolated vertex, starts the walk. Sorted incidence lists choose
the smallest unused neighbor at every iterative Hierholzer step. Weights and
properties are ignored, including non-finite weights. The original graph is
not mutated. `Edges` sorts the edge list and the traversal sorts incidence
lists, so the cost is O(V log V + E log E) for adjacency lists and
O(V² + E log E) for matrices, with O(V + E) auxiliary storage.

## Independent bounded evidence

- A raw Boolean adjacency table derives degree (loop = two), odd count and
  connectivity of the nonzero-degree support using its own integer queue.
  It does not call `Graph` or the production Hierholzer traversal.
- A separate route validator requires `E+1` nodes for any nonempty graph,
  maps each adjacent node pair back to a distinct raw unordered edge, and
  confirms that the used edge table equals the input table. Existence alone
  cannot cause a valid-route result.
- All `2^15 = 32,768` loop-inclusive five-node topologies were checked with
  both representations: 65,536 existence and route validations.
- Fixed seed `0xE017` drives 512 histories of 24 edge toggles each, 1–8
  nodes. Both representations and forward/reverse node/edge insertion are
  compared at every step: 49,152 oracle and full-route comparisons. This
  catches matrix insertion-order effects on lexical start selection.
- Native byte fuzzing bounds the graph to 0–8 nodes. After the count byte,
  up to 36 upper-triangle bytes encode loops and ordinary edges; the first
  post-edge byte selects insertion order. Missing bytes denote absent edges
  and later bytes are ignored. The failing input is replayable from Go fuzz
  corpus bytes. `BUILD` runs 3,000 executions of this target.
- An external Go module imports the package through a local `replace`,
  checks successful edge-free and path cases, and rejects disconnected
  edge-bearing support on both representations. This is import evidence,
  not registry publication.

The existence theorem for undirected graphs is separately encoded by the raw
oracle. An exact SAT encoding could also express bounded route feasibility,
but it adds no useful coverage over all five-node topology assignments and
route-edge validation. No SAT solver, unbounded proof or hosted CI claim is
made.

## Local run receipt

Base was live `origin/main` `9857662fe4b713f91722b895ace96b5605c09168`.
Before delivery, `origin/main` advanced to `5251b15e326050a9f1cb209f6bdca833c120ed01` with no changes in
this item's package, spec, backlog, receipt or lesson paths relative to the
base (as checked at that pin). The original base remains the review source.
The package's full `BUILD` with official task-local Go 1.26.1 ran vet,
race-enabled tests with coverage, build, and every declared count-bounded
native fuzz campaign. The race test reported 96.1% statement coverage. All declared fuzz
campaigns passed, including 3,000 executions of the new Eulerian target. The external module
consumer printed `adjacency_list passed` and `adjacency_matrix passed`.
The CI-S19 finishing commit records independent exact-tree correctness and
security review.
