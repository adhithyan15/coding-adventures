# DS-GRAPH-C-CYCLE-DEPTH-VERIFICATION

Issue: #24414. Base: `main@20a249dcc19d502a84caf237a79c06b3ce57baf2`. Source pins: `code/packages/c/graph/src/graph.c@7432c0c5bf5176de1c6c79376f12d67e2f492e01`, `tests/graph_test.c@9aec4f741b4cc2aa70d75ee1d92dccebb4de1af8`, `include/graph.h@f9b1943e9167f2dc4b908bdb7fa5f2ec8c95ffdb`, `BUILD@8f4d94d986d9fd10b93aa8b5e7fe5496a80a4a60`, and monolithic `CHANGELOG.md@441c379e1ba1e6186ff5f95cc6cd856568334043`.

## Contract and scope

Replace recursive `cycle_visit` with an iterative explicit frame stack in the undirected `graph_has_cycle` path. Preserve the public `int` signature and normal result for both representation values, sorted internal adjacency, disconnected components, self-loops, and edges of weight zero. A visited neighbor other than the frame's parent denotes a cycle. Graph nodes and edges remain unmodified. Use checked capacity growth and free all temporary storage; on allocation failure, return false as the API's current best-effort convention. Do not change graph headers or unrelated algorithms. The stack's size is O(V), and the scan is O(V + E) excluding the existing ordered set's lookup/insertion costs. A depth bound must not rely on the C call stack.

## Verification

1. Independently enumerate undirected edge subsets on up to four labeled nodes and compute cycle truth with union-find, not the production DFS. Include list/matrix, isolates, loops, zero-weight edges and insertion-order variants. The acceptance predicate must compare actual result to the independent model.
2. Replay deterministic seeded add/remove operations against a separate edge-set model, reporting seed, history, step and representation on failure. Feed a fabricated wrong Boolean through the same acceptance predicate and require rejection. Exercise stale-after-mutation outcomes and read-only before/after state.
3. Run a deep acyclic chain with a bounded old-source constrained-stack negative and a new-source positive under the same stack limit. Disable core files with `ulimit -c 0`; record exit status/signal and exact source/toolchain/path length. This demonstrates one bounded depth case, not unbounded safety.
4. Run package BUILD, GCC and Clang C17 builds, ASan/UBSan where available, and a copied-header/library consumer from a separate directory. Keep Windows as an unexecuted platform if unavailable. SAT may encode finite edge sets but no solver proof is claimed unless executed.

Before feature source, migrate the monolithic changelog in a separate reviewed commit: register `c/graph` in `DOC_SHARD_PLANS`, preserve rendered bytes exactly, remove only its stale CI-S20 monolith baseline row after validation, and check rank/registry merge overlap with queued Ruby/Kotlin/C# graph branches. Then add a ranked feature shard. Keep source, migration and feature review boundaries distinct.

Run exact full-tree compiled doc-shard/CI-S20/boundary/corpus checks and normal validated feature-only/combined plans. Report optional build-tool port flags and any other selected special jobs with source-backed cause. Review exact staged tree, security, CI-S19 scan/trigger/private/open-PR gates and remote preflight before a warehouse queue handoff. The designated parent agent is the sole `queue-request v1` comment poster; the release coordinator handles PR admission. The poster must verify the returned comment body and one active branch/head request.
