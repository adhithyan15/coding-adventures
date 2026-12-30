# DT00Z: Rust Graph iterative cycle current-main restack

## Pinned lineage and scope

Restack the independently reviewed warehouse branch
`warehouse/rust-graph-iterative-cycle-main@a850fd3b44e2437945669c6eb8e6b8563902f1c6`
from historical `main@93c0da19644d1ab6e2aac18d2c34ccf708b070b8` onto
`main@6d70e0b51302712dac35dd299bb7c39e1af35771`. The current and
historical base blobs agree for `graph.rs` (`b3165410`), `algorithms.rs`
(`e9ee4ef3`), `lib.rs` (`c987509a`), and `BUILD`/`BUILD_windows` (`1e0ba23f`).
The old reviewed algorithm and model blobs are `be242998` and `17afc3cd`.
Current main still tracks monolithic graph `CHANGELOG.md` blob `88023bd8`.

Commit priority and this lineage contract before source. Migrate the current
monolith into ranked shards in a separate byte-exact reviewed commit, retaining
current shared doc-shard metadata. Transplant only the old cycle implementation,
tests, depth probe, copied-crate consumer and bounded docs. Audit ranks and
merge-tree against queued Rust bridges and the corpus prerequisite; repair
shared documentation conflicts in a separate reviewed change. Do not alter
`Graph`, `lib.rs`, unrelated algorithms, BUILD recipes, or other package APIs.

## Behavior and cost

Keep `has_cycle(&Graph) -> bool` in both representations. A self-loop forms a
cycle; an undirected return to the DFS parent does not. Zero-weight edges are
present. Empty graphs, isolates, trees, disconnected components, deletions and
re-additions retain their existing answers. Use an explicit DFS frame with an
owned neighbor list and next-neighbor index. Mark a node visited when pushed,
examine each neighbor once, and pop completed frames. The query does not mutate
the graph; no ordering or concurrent-mutation contract is added.

`Graph::nodes()` sorts roots, adjacency-list neighbors come from ordered map
keys, matrix neighbors scan rows and sort, and the visited set is ordered.
Under bounded string-comparison cost, conservative bounds are
O((V+E) log(V+1)) for list storage and
O(V² + (V+E) log(V+1)) for matrix storage, with O(V+E) auxiliary storage.

## Independent and release checks

Compare both representations against a test-owned union-find oracle over
undirected edge sets across finite masks, seeded byte histories, direct
loop/zero/deletion cases and fabricated skipped/stale answers through the same
acceptance predicate. Exercise a 12,000-edge list chain. In a controlled
child process, compare historical recursive source and the iterative source
with a 256 KiB stack; the negative is specific to that source and stack limit.
Run locked Cargo tests and package BUILD, format, Clippy, and an offline copied
crate consumer. Renew compiled scoped/global doc-shard checks, CI-S20,
boundary/build-tool corpus and normal validated feature/combined plans on
the complete exact tree. Treat disposable P0 corpus integration as simulation
and distinguish it from the inherited exact-stack failure.

A bounded union-find model is not SAT proof. Native Windows execution, hosted
CI, PR, merge and publication require separate evidence. Review each exact
staged tree, commit history/security, warehouse remote and exact-head
preflight before a formal queue request. Name the corpus prerequisite and any
real Rust bridges dependency truthfully; do not post a PR or queue request
from this implementation task.
