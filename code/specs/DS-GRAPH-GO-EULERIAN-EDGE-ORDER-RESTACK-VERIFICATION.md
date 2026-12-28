# Go Eulerian trail on the edge-order stack

## Source and contract

This restack applies the reviewed Eulerian algorithm and test bytes from
`warehouse/go-graph-eulerian-trail@a3a3b15ce744df0ede3cf6259f734feabe4cdcff`
on top of final durable current-main edge-order
`warehouse/go-graph-nonfinite-latest-main@0e5770a92f954d64bcd67aeb2dfa3ad048d42afe`.
The old Eulerian restack was
`warehouse/go-graph-eulerian-edge-order-restack@a858734dca85d52c8aa2ebcb286e9cafbb8e7fd2`.
Main was `6cd9ec44b0b1a926e19f1cdf8af921a65f68ac3a` at selection;
`76d42f0b53e775d20680b85619aabc2d3f9aebf8..0bf9b36164f53e6a44bf97c06e97b29a2b24db89`
and `0bf9b36164f53e6a44bf97c06e97b29a2b24db89..6cd9ec44b0b1a926e19f1cdf8af921a65f68ac3a`
have no changes in this item's graph package, DT00, backlog, receipt, or
lesson path.
The parent `algorithms.go` blob was exactly
`932f8c4f61dd69cb52fe8a2a36aa905881787421`, matching the old
Eulerian branch's main base. The restored Eulerian `algorithms.go` blob is
`1e694ae39f9c86a0b367ea7e826bf57345fe4c4a`, with test and fuzz blobs
`e561dd9258a32e27317b3af2140f612da493c6aa` and
`4ba4da877f27d07bc6ffa4a89df36ba7394263f8` respectively. The parent
bitwise edge-order `graph.go` blob `37314e7ccc194854087fc8cc9c664c43b115e1eb`
was not replaced. Existing Bridges and ArticulationPoints remain in
`algorithms.go` from the matching base.

`EulerianTrail(*Graph) ([]string, bool)` returns a node walk using each
undirected edge once. The separate boolean distinguishes a successful
edge-free empty walk from failure. A loop contributes degree two but one
traversal; isolates do not interrupt an edge-bearing trail. More than two
odd vertices or disconnected edge-bearing support fails. The algorithm
chooses the lexical smallest odd vertex when there are two, otherwise the
smallest non-isolated vertex, then chooses the lexical smallest unused
neighbor during iterative Hierholzer traversal. Weights and properties,
including nonfinite weights now ordered by `Edges`, do not affect the walk.

## Independent bounded evidence

- The raw Boolean adjacency table computes degree and connectivity of the
  nonzero-degree support independently of `Graph` and the production walk.
  A separate validator requires `E+1` returned nodes and exactly one use
  of each raw unordered edge, including loops.
- All `2^15 = 32,768` loop-inclusive K5 topologies are checked in both
  representations: 65,536 existence and route validations.
- Fixed seed `0xE017` drives 512 histories of 24 edge toggles on 1–8 nodes;
  both representations and forward/reverse insertion run at every step:
  49,152 further oracle and full-route comparisons.
- Native `FuzzEulerianTrailRawEdgeModel` bounds input to 0–8 nodes and up to
  36 upper-triangle bytes; the first post-edge byte chooses insertion order.
  Missing bytes mean absent edges and later bytes are ignored. The input is
  replayable from Go's fuzz corpus. BUILD runs 3,000 executions.
- A separate external module imports the public graph API through a local
  `replace`, checks edge-free success, a weighted path containing NaN and
  infinity, and disconnected support for both representations. This is
  import evidence, not registry publication.

A SAT encoding could express bounded Eulerian existence, but the five-node
space is enumerated with independent degree/support and route-edge checks.
No solver, arbitrary-size proof, hosted CI or publication is claimed.

## Local gates

Official Go 1.26.1 was provisioned task-locally in `/dev/shm`. Focused
K5/seeded tests, the 3,000-execution native Eulerian fuzz target and the
external consumer passed. The full package `BUILD` passed vet, build,
race-enabled tests at 96.1% statement coverage, and every declared native
fuzz campaign including finite and nonfinite edge-order targets. These
are local source gates, not a hosted CI claim. Independent exact-tree
correctness and security review remains pending before the finishing commit.
