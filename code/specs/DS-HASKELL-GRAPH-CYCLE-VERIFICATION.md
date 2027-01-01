# Haskell Graph undirected cycle query and verification

Issue: #24517. Base: `main@c1929fc4d83ce06c3659d2fad00028ac75413497`.
Parent: `warehouse/haskell-graph-zero-weight-main-24510-58ad454f@867f6443123e584aa5f39c801360589c35d578dc`.
Parent Graph.hs blob: `9510fc7c4bc544e9cf39a5ed107e87c2d9cdf91b`;
GraphSpec.hs blob: `041a0d01501d5ce0ffad72cc5d2fd7ea8fc6221a`.
The reviewed bipartite branch `warehouse/haskell-graph-bipartite-parent-867f-24513@00a714e1693c2c558ccee221dca858ef037c9555`
is a sibling and is not carried by this branch.

## Contract

Export one pure `hasCycle :: Graph -> Bool` query for the one existing opaque
undirected adjacency-map representation. A cycle is a closed walk containing
at least one edge and no repeated vertices except the start/end; a self-loop
is a cycle. Trees, paths, isolates and the empty graph return `False`. A
triangle, an even cycle, a loop or a cyclic disconnected component returns
`True`. Zero- and negative-weight edges count as edges. Vertex identity is
the exact `String`, including empty, Unicode and case-distinct labels.
Graph, node and edge property bags do not influence the answer, and the query
does not mutate or expose adjacency. There is no new size parameter or index
to reject; existing missing-node `Either` behavior stays intact.

Visit every component with an explicit queue carrying each node's parent and
an explicit visited set. When visiting a neighbor, skip only the reverse
edge to that node's parent. An already visited other neighbor proves a cycle;
mark newly queued vertices immediately, so each is queued once. A self-loop
therefore detects a cycle, including at zero weight. Inspect O(V+E)
adjacency entries with O(log V) map/set operations and O(V) queue/visited
entries. Use strict state/tail iteration for a deep path, and stop on the
first detected cycle.

## Verification plan

Add a direct regression first and retain the expected missing-export failure
against the parent source. Test empty, isolated, disconnected, tree/path,
triangle, square, loops, zero/negative weights, exact labels, immutable
properties, and removal/re-addition. Own a canonical edge set in the test;
compare the public query with an independent union-find cycle oracle across
every loop-inclusive presence mask on zero through four named vertices
(1,099 graphs). Replay fixed seeded mutations with adds, overwrites, removals
and loops, asserting after every step; reject a fabricated wrong result with
the same comparator. Exercise a 12,000-edge path for traversal stack depth.
If a SAT solver is available, use a finite induced-subset edge-count cycle
characterization as a cross-check of the test oracle, not a proof of Graph.hs.

Run package `BUILD`, `BUILD_windows` Cabal command on Linux, outside-source
Cabal consumer and measured HPC coverage with SHA-verified task-local
GHC/Cabal. Linux execution of `BUILD_windows` is not native Windows evidence.
Run full doc-shard, CI-S20, source-input boundary, corpus and normal Go plan
gates, and inspect optional selected jobs. Require independent exact-source
and security review before CI-S19 warehouse push. The sibling can be
warehoused now but cannot be queued until zero-weight parent merges and this
branch is restacked on the parent's squash. Preserve sibling independence.

## Executed evidence

The old parent Graph.hs blob `9510fc7c4bc544e9cf39a5ed107e87c2d9cdf91b`
was copied byte-for-byte outside the repository. With SHA-verified task-local
GHC 9.4.8, a direct import/use failed as expected with `Variable not in
scope: hasCycle :: Graph -> a0`. The implemented Graph.hs blob is
`e55d36a704b66e6b2d8179392f66c069f3667a23`; GraphSpec.hs is
`38d931f18d863d0f9d7dca7a36180a998fb9f7cf`. Their outside-source
package copy hashes matched these blobs before Cabal tests.

Hspec passed 18/18 examples in 0.2876 seconds, including named empty,
disconnected late-cycle, loop, zero-weight, exact-label, property and
immutable-original cases; every 1,099 loop-inclusive presence mask on zero
through four vertices; 32 fixed seeds with 128 mutations each (4,096 steps);
a fabricated wrong cycle answer rejected by the actual test-owned oracle
comparator; and a 12,000-edge path. The enumeration varies edge presence,
while direct/replay cases vary weights. The independent Z3 script checked
the same 1,099 finite cycle instances, including 1,050 cyclic masks; Ruff
passed. Z3 validates the finite union-find oracle, not the Haskell source,
and these bounded cases are not a proof for larger graphs.

`bash BUILD` and the `BUILD_windows` Cabal command passed on Linux with
SHA-verified GHC 9.4.8 and Cabal 3.10.3.0. Native Windows remains untested.
An outside-source Cabal path-dependency consumer built and exercised the
public cycle query. HPC measured Graph library coverage at 84% expressions
(415/492), 79% alternatives (31/39), and 53% top-level definitions (34/64).
These are measurements, not exhaustive verification.

On the full tracked release tree, the document-shard suite passed 1,051/1,051;
CI-S20 reported no new violations across 693 shard directories and its 44
policy tests passed. The repository-source-input boundary was in sync and the
corpus validator passed 210 cases across 328 files. The current-main corpus
consumer suite failed one of four tests because the engram-docs comment-only
path is not yet accounted for; reviewed corpus prerequisite
`warehouse/corpus-comment-only-main@62a4ae10442c7fea45c9475d327f90254108954f`
fixes that separately. Do not read this as a pass on the isolated child tree.

The normal Go PR plan from the Haskell zero-weight parent to feature head
`a48aaf186abf15679359bb349ed5bb35ae15d06f` has SHA-256
`77b404c0237f8011a901ab2341ff1d0857bb5c8570508b54f90b127568aac971`:
6,547 packages discovered, 74 affected, `force=false`. Haskell Graph,
directed-graph, and Haskell build-tool are genuinely BUILD-affected. The
current-main selector also marked six unrelated Unicode 17 conformance jobs
true; they were **not run**. This is the known scheduling debt fixed by queued
selector `warehouse/unicode17-selector-main-24511@d4f614aa049d804777562da1a3f149cf3d71d017`.

## Disposable prerequisite integration

The release branch contains no selector, guard, corpus, or bipartite-sibling
ancestry. A disposable full-tree baseline merged the zero-weight parent,
reviewed Unicode selector, doc-shard guard
`warehouse/doc-shard-registration-guards-main-9119@53f177dba2dc1fc218a9d026e90419acde125116`,
and corpus correction into commit
`a195d7eb059c09ff58dbabd719362844b34e7058` (tree
`3694d6ebf5f756da0569867263ee26ee205407b0`). Merging the reviewed cycle
feature there produced `73b95e0b89c2131631102aaa33099f0bd7eb7a40`
(tree `9e5e74e681163f87d3c67550b13f0d0fd04da774`) without a conflict.
The baseline-to-feature normal Go plan SHA-256 is
`0678e07bf7c0b5aee33337f2b0178e78c0b79766d85bb200e9514268ddd27c48`:
6,547 packages, 74 affected, `force=false`; genuine Haskell build-tool BUILD
selection remains, all six Unicode jobs are false, and no CI job is selected.
The synthetic corpus consumer suite passed 6/6 and the guard's executable
index controls passed 5/5. This is bounded
local integration evidence, not a hosted CI run, a future-main guarantee,
or a claim that all 74 package BUILD commands were executed.

The bipartite sibling `00a714e1693c2c558ccee221dca858ef037c9555`
conflicts with this feature in Graph.hs, GraphSpec.hs and README when the two
unmerged branches are combined; its changelog rank is distinct. Sequence
these siblings after their shared parent merges, then restack and resolve
their additive API/test changes. This cycle branch remains warehouse-only
until its zero-weight parent merges and it is restacked on the parent's squash.
