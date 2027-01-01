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

Pending implementation and exact-source gates.
