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

The old-source regression failed as expected: `edgeWeight` returned
`Right 1.0` for an inserted zero-weight edge instead of `Right 0.0`.
The feature source at `a85beab4d18c423ad51437e66433545bfecf05d4`
removes only that coercion. Its Haskell graph package passed 11/11 Cabal
examples, including the property setter and reset behavior. The test-owned
edge model enumerated 1,099 edge-presence masks for zero through four named
vertices with deterministic weights chosen from zero, -2.5 and 3. This does
not enumerate every possible weight assignment. Thirty-two fixed seeds
replayed 128 mutations each (4,096 steps); the same comparator rejected an
injected wrong answer. The `Integer` seed state makes the replay independent
of 32-bit versus 64-bit `Int` arithmetic. The separate Z3 check found 20
finite witnesses and an UNSAT absent-versus-zero oracle mismatch over ten
canonical loop-inclusive slots. Z3 checks the finite oracle, not `Graph.hs`.

With a SHA-verified task-local GHC 9.4.8 and Cabal 3.10.3.0, `bash BUILD` and
the `BUILD_windows` Cabal commands run on Linux passed. Native Windows has not
been tested. An outside-source Cabal path-dependency consumer built and
observed zero retained. HPC measured 81% of Graph library expressions
(336/412), 69% of alternatives (18/26), and 52% of top-level definitions
(33/63). These are coverage measurements, not exhaustive validation.

The old monolithic changelog was reconstructed byte-exact by `--unshard`
(SHA-256 `c1564f4318a13f5cfb9296706099f9fa2de122b51dcd46f8bfda173b7fa67e4e`).
The full doc-shard suite passed 1,051/1,051 cases; CI-S20 found no new
violations and its 44 policy tests passed. Source-input boundaries were in
sync, and corpus validation passed 210 cases across 328 files. The normal Go
planner on `main@c1929fc4d83ce06c3659d2fad00028ac75413497` discovered
6,546 packages and marked 82 affected; plan SHA-256 is
`42bbbf8679f9ae8419b63983ccfc88432f8df4b09aa6635b3d0f86470e02a6d1`.
It selected `human-language-corpus` and six `unicode17-{dart,elixir,haskell,lua,perl,swift}-conformance`
jobs. The six Unicode jobs were **not run**. Their selection is tracked as
P0 scheduling debt in #24511: Graph genuinely reaches the Haskell build tool
through `directed-graph`, while each Unicode gate broadly selects every
build-tool port. The graph branch does not change that selector.

Disposable merge-tree checks were clean against reviewed guard
`warehouse/doc-shard-registration-guards-main-9119@53f177dba2dc1fc218a9d026e90419acde125116`
and corpus `warehouse/corpus-comment-only-main@62a4ae10442c7fea45c9475d327f90254108954f`
individually. They are pairwise compatibility evidence, not a combined hosted
CI result. Independent review and CI-S19 interim warehouse push covered
exact feature head `a85beab4d18c423ad51437e66433545bfecf05d4`.
That original single-branch plan remains historical evidence of the selector
debt. It is not a claim that the six selected jobs passed.

## Post-selector release integration

The Haskell branch remains independent at reviewed
`bfa956d09100e61b70d25de78a4bb6138e289a90` on
`main@c1929fc4d83ce06c3659d2fad00028ac75413497`; it contains no unmerged
selector, guard or corpus commits. Disposable integrations merged the four
reviewed branches in both Haskell-first and prerequisites-first orders and
produced the same tree `872c38c7ddaedca719b74e8ee910d6438b609b6c`.
The prerequisite baseline `326ee00979829223b525d6c19036abb240cd80d3`
contains selector `warehouse/unicode17-selector-main-24511@d4f614aa049d804777562da1a3f149cf3d71d017`,
guard `warehouse/doc-shard-registration-guards-main-9119@53f177dba2dc1fc218a9d026e90419acde125116`,
and corpus `warehouse/corpus-comment-only-main@62a4ae10442c7fea45c9475d327f90254108954f`.
The normal Go plan from that baseline to Haskell-on-top synthetic head
`e6fd0be9f69db3c4fd2943fb27f5f05ddbb0ba7b` has SHA-256
`d47218783de94acfac1a20134684f588f7d5cf15297a6264242296dc03b93838`:
6,547 packages discovered, 82 affected, `force=false`, Haskell build-tool
genuinely BUILD-affected, all six Unicode 17 conformance jobs false, and only
`human-language-corpus` selected. This is exact local integration evidence,
not a hosted result or proof for future main changes.

The combined Graph.hs blob remained `9510fc7c4bc544e9cf39a5ed107e87c2d9cdf91b`.
From a byte-identical outside-source package copy, SHA-verified task-local
GHC 9.4.8 and Cabal 3.10.3.0 ran `BUILD`, direct Cabal tests (11/11), and the
`BUILD_windows` command on Linux; native Windows is still untested. The
bounded Z3 oracle repeated 20 witnesses and the UNSAT absent/zero check, and
Ruff passed. On the full combined tree, doc-shard passed 1,052/1,052,
CI-S20 found no new violations and its 44 policy tests passed, source-input
boundaries were in sync, corpus validation passed 210 cases/328 files, and
the corpus consumer suite passed 6/6. The plan's 82 package BUILD commands
were not all run locally. The Haskell release queue must list selector,
guard and corpus in `after` and be rechecked when those branches land.
