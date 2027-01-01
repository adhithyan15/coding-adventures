# TypeScript undirected Graph lazy traversal iterators

Issue: #24518. Main source base:
`c1929fc4d83ce06c3659d2fad00028ac75413497`; Graph algorithm blob
`fb5c62b2f6ad8dd331fa10d92e0a4addcd13242a`, storage blob
`810da2241267990c54090704c56e2d962e67faf8`, export blob
`4f1389a62de92394f2397c25d338b6eafee0d9dc`, test blob
`13ea1b96aa18b183bdcf88e158ceb85207d57167`.
Warehouse parent:
`warehouse/typescript-graph-worker-traversal-reads-stack@88ed2a71747d8a302047f88781cd3e4f2ec4f999`.
The parent owns the Graph changelog migration (ranks 00010–00120) and has
byte-identical algorithm/storage/export/test blobs. This branch does not
carry current-main merges into the unmerged parent. It is warehouse-only
until that parent merges and this feature is restacked on its squash.

## Interface and behavior

Export `bfsIterator<T>(graph: Graph<T>, start: T): IterableIterator<T>` and
`dfsIterator<T>(graph: Graph<T>, start: T): IterableIterator<T>` from the
package entry point. They are one-pass iterators that yield nodes on demand;
constructing one captures the graph's **entire node and adjacency snapshot**
before returning, but does not produce the traversal result. This deliberate
upfront O(V+E) capture makes results independent of later mutations, including
node/edge insertion, deletion, weight and property changes. For a matrix,
capturing adjacency scans O(V²) cells; a list scans O(V+E) entries. Callers
choosing an iterator trade memory/upfront work for a stable traversal view.
No concurrent or reentrant mutation is supported during the synchronous
snapshot operation; subsequent mutations have no effect on the iterator.

A missing `start` throws the existing `Error("Node not found: ...")`
synchronously at iterator construction, including for an empty graph. Node
identity follows the graph's `Map`/`Set` identity semantics; `0`, `false`,
empty strings, objects and symbols remain distinct as the graph defines.
Only the start component is yielded. Undirected loops and zero-weight edges
do not duplicate a yielded node. Snapshot neighbor order is the existing
`compareNodes` stable sort, so both representations yield the same order as
`bfs` and `dfs` on the same initial graph. BFS marks nodes when enqueued and
uses an indexed queue so dequeue does not shift the whole array. DFS keeps
the eager algorithm's visited-on-pop, reverse-sorted stack semantics; a
vertex may be scheduled more than once before it is yielded, which preserves
the existing eager DFS order on cross edges. Each node is yielded at most
once. Existing eager API signatures and behavior remain unchanged.

With `d(v)` snapshot degree, sorting work is
O(sum d(v) log(d(v)+1)) comparisons and traversal scans O(V+E) adjacency
entries. BFS uses O(V) queue/visited entries in addition to the O(V+E)
snapshot; DFS may hold O(E) scheduled entries in the worst case because it
preserves eager order. Iterator construction is not O(1), and no claim of
lock-free or thread-safe mutable `Graph` access is made.

## Verification plan

Commit this contract before implementation. Compile a direct consumer against
the parent first and retain the expected missing-export failure. Exercise
both representations on empty/missing start, isolated, path, diamond/cross
edge, loop, disconnected, zero weight, numeric/string/object/symbol keys,
and mutation after iterator construction and between `next()` calls. Check
eager parity and one-pass iterator behavior without rewriting eager APIs.

Maintain a test-owned node/edge model independent of production `neighbors`
and enumerate all 1,099 loop-inclusive edge-presence masks on zero through
four vertices for both representations. Compare full order and yielded set
using a separate finite reference implementation. Replay fixed mutation
histories with snapshot points and retain the seed/step counts. Reject a
fabricated wrong sequence using the same comparator. Test an indexed-queue
deep path that would expose recursion or repeated `shift()` costs. A bounded
SAT reachability cross-check may validate the finite model's reachable sets,
but cannot prove TypeScript iterator order or unbounded behavior.

Run Node 24 package BUILD, tests and coverage, dependent package BUILDs,
strict NodeNext compilation against an installed `npm pack` artifact,
doc-shard/CI-S20/source boundary/corpus and normal Go plan checks. Measure
indexed dequeue against `shift()` on fixed, disclosed local inputs without
claiming general hardware speedup. Audit selected optional-port jobs rather
than treating an unrun selection as validated. Require independent exact
source/security review and CI-S19 warehouse push/remote verification. A
formal queue request may follow only after the parent merges, restack and
fresh exact preflight.

## Executed evidence

The parent export negative compiled a strict NodeNext `.mts` consumer against
the original `index.ts@4f1389a62de92394f2397c25d338b6eafee0d9dc` and
failed with `TS2305: no exported member 'bfsIterator'`. The feature source
head is `f1242f37572ca09173a79856bf9ae9afe5bf5b7c` (tree
`c65fd9d6af97183fdc714bd052727b5cd5c6b8eb`), with algorithm blob
`720053b729ed26ef098002e1b9201f8a28a7a6b7`, entry blob
`f85f4200749e1d533e46a1944d85beb959654c51` and test blob
`ecbea67d619869f1a7f7d914983539b1612752cc`.

On Node 24.22.3, the package's normal test compilation and suite passed
201/201 tests plus 2/2 coverage-report parser tests. The new focused tests
passed 7/7 on both list and matrix representations: all 1,099
loop-inclusive presence masks for n=0..4 **per representation** and every
start, 32 fixed seeds × 128 mutation steps per representation (8,192 total),
topology changes after capture, a fabricated wrong sequence rejected by the
same model comparator, missing-start/one-pass/mixed-key cases, and a
12,000-edge list path. The test-owned numeric-key oracle independently owns
its nodes/edges and uses a simple finite reference traversal. Its numeric
ordering agrees with `compareNodes` on 0..3; it does not independently cover
arbitrary-key sorting. Direct mixed-key tests check identity and eager order
parity. The Z3 script returned UNSAT for 30 symbolic reachability
equivalences covering all 1,099 masks on n=0..4, and a deliberately wrong
answer was SAT; Ruff passed. This checks a finite reachability model, not
the TypeScript source, traversal order or unbounded graphs.

The Node 24 package `BUILD` commands passed: DisjointSet `npm ci`/build,
Graph `npm ci`/build, checked-in worker corpus 256/256, Graph coverage and
the existing strict packed WorkerGraph consumer. The Graph scoped coverage
report measured 98.04% lines, 95.68% branches and 99.11% functions over the
six emitted Graph sources; this is coverage evidence, not exhaustive proof.
A separate fresh packed Graph+DisjointSet install compiled under strict
NodeNext and executed the public `bfsIterator`/`dfsIterator` API for both
representations. The Go planner identifies DisjointSet as the direct Graph
prerequisite and no direct Graph dependent package in this source tree.
Native Windows `BUILD_windows` remains untested.

The source-checkout queue benchmark on Node 24.22.3, Linux/x64, AMD EPYC
9V74 (7 timed trials, 3 warmups) measured shift/indexed median milliseconds
as 0.364/1.295 at 2,048 elements, 2.679/0.430 at 8,192 and 82.309/2.205
at 32,768. Small inputs favored `shift()` in this run. These are queue-only
JIT/GC-sensitive timings, not a whole-graph, cache-miss or portable speedup
claim.

## Repository gates and dependency hold

The child-only normal Go plan from worker traversal parent `88ed2a71` to
feature head `f1242f37` has SHA-256
`86ec76a6553da5f34d8dee7a9af0b4ab521a8c9504f2657cf2cd9f1f329fb71b`:
6,536 packages, two BUILD-affected (Graph and its DisjointSet prerequisite),
`force=false`, no selected CI job. It uses the older worker-parent repository
registry. The parent's full doc-shard suite ran 1,025 tests with 1,022 pass
and three Books registration failures; compiled doc-shard check passed.
These failures are not an iterator algorithm failure.

For current-main compatibility, a disposable full-tree baseline merged
`main@c1929fc4d83ce06c3659d2fad00028ac75413497`, reviewed doc-shard
guard `53f177dba2dc1fc218a9d026e90419acde125116`, Unicode selector
`d4f614aa049d804777562da1a3f149cf3d71d017`, and corpus correction
`62a4ae10442c7fea45c9475d327f90254108954f` into
`2c9dbc968713f19f3675acf42519541b27c27e15` (tree
`3d3d40fa5c3aee53f9e702bad72df08c728bec76`). Merging the child there
required one additive `doc-shard-cli.ts` resolution retaining both
current-main Python storage-sqlite and worker TypeScript Graph plans. That
produced `2cf9adee189b06974883c49bab2e93680c23ff87` (tree
`13ea199b955f2e75b69896345f36c3fb69b04ff5`). Independent read-only
review found no resolution issue. Its full doc-shard suite still failed three
of 1,052 tests because the worker parent migration omitted its Books
append-only glob and tracked aggregate argument. P0 #24520 records the
source-pinned worker-parent restack/fix requirement; existing guard #24451
covers seven *other* graph paths.

Adding exactly those two literal Books entries **only in the disposable
tree** gave `95e9ed001623119af3a992b5b1794aac9e8d2db1` (tree
`a7555d790a63cc7ce2697e37a2592756d710e926`) and made the full
doc-shard suite pass 1,052/1,052. The compiled check passed. On the
combined source, CI-S20 passed 44/44 policy tests with no new violations
across 693 shard directories; repository-source-input boundary was in sync;
corpus validator passed 210 cases/328 files; reviewed corpus consumer suite
passed 6/6; guard index controls passed 5/5. These are bounded synthetic
compatibility results, not passes on the isolated release branch or hosted
CI.

The normal Go plan from baseline `2c9dbc96` to combined child has SHA-256
`b2d8f19aba4e963fa6457d89c7adbf8dbbc45ae75b7015a6e585fd8e8356be4c`:
6,547 packages discovered, 10 BUILD-affected, `force=false`, and only the
`human-language-corpus` CI selector true; optional Unicode/build-tool-port
jobs are false. The synthetic Books control did not change this plan digest.
Graph, DisjointSet and the changed human-language-data metadata package were
built locally; not all 10 planned BUILD commands or hosted CI jobs were run.
The child branch contains none of the current-main/guard/selector/corpus
integration commits. No formal queue request or PR is permitted until the
worker parent is corrected, merged, and this child is restacked and re-gated.
