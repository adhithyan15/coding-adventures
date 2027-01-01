# Haskell Graph bipartite query and verification

Issue: #24513. Base: `main@c1929fc4d83ce06c3659d2fad00028ac75413497`.
Parent: `warehouse/haskell-graph-zero-weight-main-24510-58ad454f@867f6443123e584aa5f39c801360589c35d578dc`.
The parent Graph.hs blob is `9510fc7c4bc544e9cf39a5ed107e87c2d9cdf91b`;
its GraphSpec.hs blob is `041a0d01501d5ce0ffad72cc5d2fd7ea8fc6221a`.

## Contract

Export one pure query, `isBipartite :: Graph -> Bool`, for the existing one
undirected adjacency-map representation. A graph is bipartite exactly when a
two-color assignment exists for every vertex and each edge joins unlike
colors. The empty graph, isolated vertices, trees, and even cycles return
`True`; an odd cycle or any self-loop returns `False`, including in a
disconnected component. A zero- or negative-weight edge still counts as an
edge, and edge/node/graph property bags have no bearing on the answer.
String labels are exact identities, including empty strings, Unicode and
case distinctions. The query neither changes the graph nor exposes the
private adjacency map. There is no new index or size parameter to reject;
the existing graph APIs retain their missing-node `Either` behavior.

Traverse each uncolored connected component with a queue and an explicit
color map. A neighbor of the current vertex receives the opposite color;
an already colored neighbor with the same color disproves bipartiteness.
Each vertex is queued once, and each adjacency entry is inspected once.
The queue and color map use O(V) auxiliary entries; adjacency scans perform
O(V+E) visits with O(log V) map operations. Use strict state/tail iteration
to avoid traversal stack growth proportional to a deep path. Stop as soon
as a conflicting edge is found.

## Verification plan

First add a direct regression against the parent source and retain its
expected missing-export failure. Add direct cases for empty, isolated,
disconnected, even and odd cycles, loops, zero/negative weights, exact labels,
property immutability, removal and re-addition. Build a test-owned canonical
edge-set oracle independent of production traversal and enumerate every
loop-inclusive presence mask on zero through four named vertices (1,099
graphs), checking an exhaustive two-color assignment search. Replay fixed
seed mutation histories with adds/overwrites/removes/loops and a fabricated
wrong result rejected by the same comparator. Record exact seeds and steps;
test a deep path that would expose recursive stack growth. If a SAT solver is
available, cross-check the finite oracle only, with an explicit proof limit.

Run the package's `BUILD` and `BUILD_windows` Cabal command sequences with a
SHA-verified task-local GHC/Cabal, plus an outside-source Cabal consumer and
measured library coverage. Running `BUILD_windows` on Linux does not prove
native Windows behavior. Add one ranked feature changelog shard and a README
example. Gate the release tree with doc-shard, CI-S20, source-input boundary,
corpus and the normal Go planner; inspect selected optional gates before
publication. Require independent exact-source and security review before
CI-S19 warehouse push. The child may be warehoused now but must not be
queued until the parent PR merges and the child is restacked on its squash.

## Executed evidence

The old parent Graph.hs blob `9510fc7c4bc544e9cf39a5ed107e87c2d9cdf91b`
was copied byte-for-byte outside the repository. With SHA-verified task-local
GHC 9.4.8, a direct import/use failed as expected with `Variable not in
scope: isBipartite :: Graph -> a0`. The implemented Graph.hs blob is
`275594b5e169fd7aa10e8ebbae6ea35bdd5d8be4`; GraphSpec.hs is
`c848c8a6667c1a32037edfc29ce6cec131dae12f`. Their outside-source
package copy hashes matched those blobs before Cabal tests.

Hspec passed 18/18 examples in 0.1834 seconds, including direct component,
loop, weight, exact-label, property and immutable-original cases; every 1,099
loop-inclusive presence mask on zero through four vertices; 32 fixed seeds
with 128 mutations each (4,096 steps); a fabricated wrong bipartite answer
rejected by the actual test-owned oracle comparator; and a 12,000-edge path.
The enumeration varies edge presence, while direct/replay cases vary weights.
The independent Z3 script checked the same 1,099 finite coloring instances,
including 1,047 non-bipartite masks; Ruff passed. Z3 validates the finite
oracle, not the Haskell source, and these bounded cases are not a proof for
larger graphs.

`bash BUILD` and the `BUILD_windows` Cabal command passed on Linux with
SHA-verified GHC 9.4.8 and Cabal 3.10.3.0. Native Windows remains untested.
An outside-source Cabal path-dependency consumer built and observed both a
zero-weight path and an odd cycle. HPC measured Graph library coverage at
84% expressions (413/490), 80% alternatives (32/40), and 53% top-level
definitions (34/64). These are measurements, not exhaustive verification.

On the full tracked release tree, the document-shard suite passed 1,051/1,051;
CI-S20 reported no new violations across 693 shard directories and its 44
policy tests passed. The repository-source-input boundary was in sync and the
corpus validator passed 210 cases across 328 files. The current-main corpus
consumer suite failed one of four tests because the engram-docs comment-only
path is not yet accounted for; reviewed corpus prerequisite
`warehouse/corpus-comment-only-main@62a4ae10442c7fea45c9475d327f90254108954f`
fixes that separately. Do not read this as a pass on the isolated child tree.

The normal Go PR plan from the Haskell zero-weight parent to source/test head
`ed08cf6ed83857c3f7d0a93a3e0adee5a9054e76` has SHA-256
`77b404c0237f8011a901ab2341ff1d0857bb5c8570508b54f90b127568aac971`:
6,547 packages discovered, 74 affected, `force=false`. Haskell Graph,
directed-graph, and Haskell build-tool are genuinely BUILD-affected. The
current-main selector also marked six unrelated Unicode 17 conformance jobs
true; they were **not run**. This is the known scheduling debt fixed by queued
selector `warehouse/unicode17-selector-main-24511@d4f614aa049d804777562da1a3f149cf3d71d017`.
The initial feature-only plan at `1092779e8b939946163d3329bf040bcce9fbbdf1`
had the same digest and selection; the SAT-result hardening did not change
package or CI selection.

## Disposable prerequisite integration

The release branch contains no selector, guard, or corpus ancestry. A
disposable full-tree baseline merged the zero-weight parent, reviewed Unicode
selector, doc-shard guard
`warehouse/doc-shard-registration-guards-main-9119@53f177dba2dc1fc218a9d026e90419acde125116`,
and corpus correction into commit
`9988c2369d7c1e220a30b7089ae084d97663fb70` (tree
`3694d6ebf5f756da0569867263ee26ee205407b0`). Merging the reviewed child
feature and its SAT-result hardening there produced
`515a6ab6b0dabd3e785aa376e323988a7be0452e` (tree
`1b22a5552bb032607da56e7453f856e7d21909bb`) without a conflict.
The baseline-to-child normal Go plan SHA-256 is
`45571c6e8d785121015e1c33a0c145315e288b7ba758c15f0d8d93991f51db77`:
6,547 packages, 74 affected, `force=false`; genuine Haskell build-tool BUILD
selection remains, all six Unicode jobs are false, and no CI job is selected.
The synthetic corpus consumer suite passed 6/6 and the guard's executable
index controls passed 5/5. This is bounded local integration evidence, not a
hosted CI run, a future-main guarantee, or a claim that all 74 package BUILD
commands were executed. The child remains warehouse-only until its parent
merges and the child is restacked onto the parent's squash.
