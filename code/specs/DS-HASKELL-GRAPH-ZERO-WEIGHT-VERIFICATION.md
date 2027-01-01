# Haskell graph zero-weight contract and verification

Issue: #24510. Base: `main@c1929fc4d83ce06c3659d2fad00028ac75413497`.
The graph implementation is `code/packages/haskell/graph/src/Graph.hs@463fd142d4571b824cdcd03f8343c35c96b28d19`;
existing tests are `test/GraphSpec.hs@a714a64bf9df2b0e48aa97628631b312968574f9`.

## Contract

Zero is a valid edge weight, distinct from an absent edge. `addEdge` and
`addEdgeWithProperties` retain every supplied finite weight, including zero,
in both directions of the one undirected adjacency-map representation. The
canonical edge and its `"weight"` property report the same value. An
existing edge is overwritten by the next insertion, including an overwrite
to or from zero. Self-loops, enumeration, removal and re-addition follow the
same rule. Missing-edge lookups keep their existing `Left` behavior; the
graph remains immutable. The separate property API still accepts numeric
zero through `setEdgeProperty`, and `removeEdgeProperty ... "weight"`
continues to reset that property and the adjacency weight to one. No new
representation, bipartite query, concurrency feature or publication is in
scope.

## Verification plan

First run a regression against the pinned old source and retain its expected
failure. Add direct cases for insertion, overwrite, reverse lookup, canonical
edge enumeration, neighbors, a zero-weight loop, metadata, removal and
re-addition, plus the existing weight-property set/reset semantics. Check a
test-owned finite edge-state model that distinguishes absent, zero and other
weights on up to four named vertices; compare public observations rather than
copying the production adjacency representation. Replay fixed-seed mutation
histories with adds, overwrites, removals and loops; include an injected wrong
answer that the same assertion must reject. Record exact counts and seeds.
If a SAT solver is available, cross-check only that finite oracle and state
its proof limit; enumeration and SAT do not prove arbitrary Haskell source
behavior.

Run the package's `BUILD` and `BUILD_windows` Cabal command sequences with a
pinned task-owned GHC/Cabal, an outside-source Cabal path-dependency consumer,
and measured coverage if the toolchain supports it. Running `BUILD_windows`
on Linux does not establish native Windows behavior. Preserve the historical
monolithic changelog byte-for-byte when migrating it to ranked `CHANGELOG.d`
shards in a separate commit. Add a separate feature shard, register the
doc-shard plan, Books glob and tracked aggregate guard, and maintain the
per-plan test floor. Gate the exact release tree with full doc-shard tests,
CI-S20, source-input boundary sync, corpus validation, and the normal Go
planner; check optional build-tool job selection. Require independent source
and security review before CI-S19 warehouse push and one queue request.

## Executed evidence

Pending implementation and exact-source gates.
