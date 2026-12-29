# DT00S: Integrate finite Go Edges parity with snapshot iterators

## Source pin and priority

This P1 integration starts on independently verified
`warehouse/go-graph-neighbors-iterator-main@0cef8b0b580abc9acf021f3115c99b3d8b17381c`,
with fresh `main@d93943b19d2ac17868d326181dfe52893d71da02`.
Both have `graph.go` blob `072f5f7f02636c1566eed3cbc567343cb478dad0`;
the branch holds reviewed NodesIterator and NeighborsIterator APIs/tests.
The separate finite Edges candidate is independently reviewed
`warehouse/go-graph-edges-parity-latest-main@d04c5d02dd0218e50c74989b1b83401cb4c3a86b`
with implementation `33bd1a960b618f4dd70e8ac981e6be53158ce15c`.
Its `graph.go` blob `ed8a445b759b0e0bef1ceab7087cd97b85c29694`
differs by one matrix `Edges()` endpoint canonicalization hunk; its independent
`graph_edges_parity_test.go` blob is
`464bf00429f79a986deb1c7697500972e17c1394`.
The old branch's unranked shard, monolithic metadata, receipt and stale
backlog status do not belong on this strict sharded iterator stack. Preserve
both iterator source/test APIs and all current BUILD lines.

## Contract

For each finite edge present in an adjacency matrix, canonicalize endpoint
labels before constructing `WeightedEdge`, matching adjacency-list output
regardless of node registration order. Preserve the existing sort by weight
and endpoints, one emission per self-loop, zero-weight input normalization,
and unchanged graph state. The existing `GraphSnapshot.Edges()` and
`EdgesIterator()` observe this corrected owned result through their current
methods. No new public Graph API is introduced. Non-finite weight ordering is
separate work and receives no claim here.

## Verification and bounds

- Transplant only the reviewed matrix hunk and exact independent test blob.
  Run both insertion orders, equal/different finite weights, negative weights,
  self-loops and stable repeat reads. The independent plain-slice oracle
  enumerates 64 simple four-node edge subsets × three nonzero weight states ×
  two representations × two registration orders (768 comparisons). Replay
  fixed fuzz seeds and 30,000 bounded `FuzzEdgesCanonicalParity` executions.
  Execute the old-source endpoint-order mutant and verify rejection by the
  same parity assertion. Exercise NodesIterator and NeighborsIterator
  regressions after the hunk.
- Add the fuzz command to both Linux BUILD and BUILD_windows without replacing
  current iterator commands. Run Linux vet/race/BUILD/coverage and a strict
  offline external Go module consumer for finite parity and snapshot iterator
  coexistence. Native Windows is claimed only if executed. Add a new strict
  rank above 00160 changelog shard; never commit a rendered monolith.
- Check scoped/global doc shards, CI-S20, boundary/corpus and normal validated
  feature-only/combined full-tree Go plans. Apply CI-S19 exact-history,
  private/trigger/open-PR gates and independent staged/remote blob review.
  Finite SAT/SMT encoding of edge subsets and order is feasible, but record
  whether a solver ran. The finite model and fuzz corpus do not prove all
  floating-point values, scheduling behavior, or general parity for
  non-finite weights.
