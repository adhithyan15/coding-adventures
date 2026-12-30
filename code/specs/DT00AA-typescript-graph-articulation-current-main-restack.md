# DT00AA — TypeScript Graph articulation current-main restack

## Lineage and source boundary

Restack the independently reviewed `warehouse/ts-graph-articulation-main@
8b725faf820eb0217f35180ca8e280d13950eaa8` (original parent
`main@550e1005e859183978cffd09cc466b5357feb2a3`) on
`main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`. Retain the original
`DT00AA-typescript-graph-articulation-points.md` contract. The reviewed source
feature was committed at `86640979ee70ac0c7bd83fbb0cc6834783a593ac`;
the later `8b725faf` commit pins its evidence. This is a new, separate
warehouse branch, not a replay of those commits.

Current main retains the original `graph.ts` blob
`810da2241267990c54090704c56e2d962e67faf8`, `algorithms.ts`
`fb5c62b2f6ad8dd331fa10d92e0a4addcd13242a`, `index.ts`
`4f1389a62de92394f2397c25d338b6eafee0d9dc`, and `graph.test.ts`
`13ea1b96aa18b183bdcf88e158ceb85207d57167`. `BUILD` and
`BUILD_windows` remain `8e27c963b6a458da5468b0567d3c2a5b30d6287c`
and `3a700e9d6cd7ecfe771bf21382890125ab529d3f`. The tracked graph
`CHANGELOG.md` is still `f915ee1b48c3ad592aae2d0565a21abef37c3d4e`.
Thus keep the reviewed articulation algorithm/test/API blobs where valid and
leave current Graph storage and pre-existing APIs untouched.

## Integration sequence

First migrate the tracked graph changelog to ranked shards in a separate
commit. Prove the ignored rendered view is byte-identical to the tracked
monolith and run scoped/global compiled checks and CI-S20. Then add the
iterative low-link feature, export, independent tests, README, feature shard,
and external consumer. Preserve current main's unrelated shared metadata,
especially its newer Python storage-sqlite entries in `.gitignore` and
`human-language-data/src/doc-shard-cli.ts`; reconcile the graph sharding
entries one at a time. Do not copy old shared files wholesale. Preserve the
original spec and write a new restack verification receipt with current-tree
evidence. Later TS bipartite restack must reconcile the overlapping README and
index export independently.

The contract remains `articulationPoints<T>(graph: Graph<T>): ReadonlySet<T>`:
identity-safe SameValueZero labels; both graph representations, zero-weight
edges, self-loops and isolates; iterative DFS with the root-child and nonroot
low-link rules. List storage costs O(V+E) traversal time, matrix storage
O(V²) row scans, and materialized neighbor frames O(V+E) auxiliary memory.
No result iteration order is promised.

## Renewed evidence and release boundary

On the complete exact tree run Node 22 and 24 package BUILD and targeted
coverage, test-owned five-node vertex-deletion oracle, seeded and byte replay,
12,000-node list chain, executed low-link/root mutant, and a strict installed
NodeNext consumer. Run scoped/global doc-shard, CI-S20, boundary, build-tool
and human-language corpus gates. Obtain normal validated feature-only and
fresh-main combined plans with their exact special-job flags. Re-run the
human-language corpus on a disposable merge with the reviewed P0 detector
fix, recording parents/tree and distinguishing simulation from the exact
branch. Finite enumeration and replay are bounded checks, not a SAT proof;
Windows recipe coverage is not native Windows execution.

Require independent exact-tree review before each commit, CI-S19/security
review before warehouse upload, fresh remote verification, clean merge-tree
against the queued P0 fix, and exact-head read-only preflight before a
coordinator queue handoff. This branch makes no PR, hosted CI, merge or queue
claim while the P0 request is pending.
