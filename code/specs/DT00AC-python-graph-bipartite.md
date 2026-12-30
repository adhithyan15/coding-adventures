# DT00AC: Python Graph bipartite query

Status: spec-first; implementation and release evidence pending.

## Source and isolation

This item starts from `main@f8647e056f7717fa5a18a23b6a57d26de046df0d`.
The ordinary Python graph blobs are `graph.py@1fb04c6d`,
`algorithms.py@15761443`, `__init__.py@36854d5f`, and `BUILD@07cfaedf`.
There is no bipartite API. Add an isolated `src/graph/bipartite.py` and export
its function from `__init__.py`; do not edit `algorithms.py`, because separate
unreleased bridges work changes it. Keep Graph storage and existing APIs.

Before feature source, migrate the tracked `CHANGELOG.md@c2f174ab` in its own
commit with the repository doc-shard CLI. The ignored rendered view must match
the parent monolith SHA-256
`e4b23ba24d8113160639ddd3d19004f9d1a026d7994c137263d56033f5964493`
byte-for-byte. Preserve current-main shared metadata and add a separate ranked
feature shard afterward.

## Contract

Export `is_bipartite[T](graph: Graph[T]) -> bool`. It reads without modifying
the graph and colors every connected component using an explicit queue.
Empty graphs, isolates, paths, and even cycles return `True`. Any self-loop or
odd cycle, including in a disconnected component, returns `False`. Zero-weight
edges remain edges in both adjacency-list and presence-aware matrix storage.
`Graph.nodes()` and `Graph.neighbors()` return frozensets, so neither traversal
order nor a witness coloring is part of this Boolean API.

Node labels follow Graph's hash/equality key semantics. `None` is a valid
label, so color membership must use a dictionary membership test, never a
`None` sentinel. Distinct hashable objects with the same `repr` but unequal
keys must stay distinct. The public call has no missing-node argument or new
error type: every queried node came from Graph's own node/neighbor sets.
List-backed traversal takes O(V+E) time; matrix row scans make it O(V²).
Color and queue storage take O(V) auxiliary memory, excluding Graph-owned
neighbor results.

## Verification and release bounds

Use a test-owned node/edge model and exhaustive bounded two-color assignments
as an oracle, independent of the production queue and Graph neighbor API.
Cover both representations, empty/isolate/disconnected graphs, self-loops,
zero weight, odd/even cycles, remove/re-add and equal-`repr` unequal labels.
Run deterministic mutation histories and a byte-seed corpus with a replay
filter and seed/step diagnostics; pass fabricated skipped, stale and extra
answers through the same acceptance predicate. Exercise a 12,000-node
list-backed path without recursive depth. Execute a controlled source mutant
and show the oracle rejects it. Run the official CPython package BUILD,
Ruff, MyPy, coverage and an isolated noneditable wheel consumer. `BUILD_windows`
is a recipe check unless actually executed.

Run scoped/global compiled changelog checks, CI-S20, boundary and corpus
checks, and normal validated feature-only and combined plans. The exact-stack
human-language corpus guard inherits an engram-docs comment-only false
positive until the separately queued P0 fix merges; a disposable P0 merge
simulation is integration evidence only. Independent exact-tree review,
CI-S19 history/security, trigger/open-PR checks and fresh warehouse remote
verification precede durable claims. No PR or second queue request is made
while the P0 request is pending.

Finite two-colorability can be encoded in SAT using one Boolean per node and
opposite-color constraints per edge; a self-loop is immediately unsatisfiable.
This is a feasibility account, not a solver run, certificate or unbounded
proof. Enumerated graphs, replay, fuzz and depth checks support only their
tested domains.
