# TypeScript directed graph condensation

## Goal

Add a typed `Graph.condensation()` result that represents the graph obtained by
collapsing each strongly connected component (SCC) to one vertex. The result is
an acyclic quotient graph, useful for reasoning about cyclic dependencies as a
DAG of mutually dependent groups.

## Contract

- Component membership uses the existing `stronglyConnectedComponents()`
  partition and ordering: member names and components are deterministic.
- Every graph node belongs to exactly one component; isolated nodes remain as
  singleton components. Empty input produces empty arrays.
- Quotient edges are numeric component-index pairs. Every original edge that
  crosses component boundaries contributes an edge, internal edges disappear,
  and duplicate crossings collapse to one edge. Edges are ordered by source
  then destination component index.
- The quotient is acyclic, including when the source graph permits self-loops.
- The result's TypeScript types are readonly and the returned nested arrays and
  object are frozen at runtime. Mutating the source graph or attempting to
  mutate the result cannot alter the other's state.
- The source graph is a simple directed graph: repeated insertion of the same
  edge is already idempotent, so parallel edges carry no multiplicity.

## Complexity

The existing iterative SCC algorithm plus one pass over edges takes
`O(V + E + V log V + Q log Q)` time, where Q is the number of quotient edges;
the final term sorts those edges deterministically. The returned partition and
quotient take `O(V + Q)` space, in addition to `O(V)` algorithm workspace.

## Verification

Compare membership to an independent mutual-reachability oracle; check quotient
edge completeness, acyclicity, and preservation of reachability between
components. Exercise every loop-free four-node graph, every three-node graph
with loops, seeded insertion/removal mutations, deliberately wrong edge and
partition controls, and a deep graph. The package's own build and the tests and
coverage in `directed-graph-test-cli` verify the API from source.

Divergence (#24070): this section first also required a packed strict NodeNext
ESM type and runtime consumer. The package now declares `main: src/index.ts` and
no `exports` map, because in-repo `file:` consumers load source and never build
`dist/`. A packed install is therefore not verified at run time: plain Node will
not strip types under `node_modules`. That waits for the repository-wide
publishing issue.

## Delivery status

The SCC and condensation API is implemented for current `main` in the TypeScript
directed-graph package. Pull request
[#23913](https://github.com/adhithyan15/coding-adventures/pull/23913) carries the
port. The bounded current-main port receipt records its provenance, compatibility
comparison, package and test gates, and the limits of local verification: [current-main port receipt](DS-GRAPH-TS-CONDENSATION-CURRENT-MAIN-PORT-VERIFICATION.md).
