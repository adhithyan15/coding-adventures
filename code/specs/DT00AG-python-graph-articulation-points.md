# DT00AG — Python Graph articulation points

## Source boundary and public contract

On `main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`, the ordinary
Python graph sources are `graph.py@1fb04c6d`, `algorithms.py@15761443`,
`__init__.py@36854d5f`, `BUILD@07cfaedf`, and `BUILD_windows@52d4486a`.
The tracked monolithic changelog is `CHANGELOG.md@c2f174ab`. Add
`articulation_points(graph: Graph[T]) -> frozenset[T]` in an isolated
`graph/articulation.py` module and export it from `graph/__init__.py`.
Leave `graph.py` and `algorithms.py` unchanged so the pending bridges
warehouse branch can later be restacked without an algorithm-source replay.
Do not add a Graph method or change storage.

An articulation point is a present vertex whose removal increases the
number of connected components of the remaining graph. The return value
is an unordered, immutable frozenset of the graph's own labels under its
hash/equality semantics. Labels may include `None`; distinct hashable
objects with identical `repr` values remain distinct when their
hash/equality semantics do. No iteration order or object-identity (`is`)
promise is made. Empty, singleton, isolated, and disconnected components
follow the same definition. The result contains no self-loop-only vertex;
zero-weight edges are present edges in both representations. The query
does not mutate graph nodes, weights, edges, or properties. Concurrent
mutation during a query is outside this ordinary Graph contract.

Use iterative undirected Tarjan discovery/low-link traversal. Materialize
each visited node's `Graph.neighbors(node)` once, advance a stored frame
neighbor iterator/index, skip the undirected parent edge using graph
hash/equality semantics, and propagate child low links on frame return.
The DFS root is a cut vertex only with more than one DFS child; a
nonroot parent is a cut vertex when a child has
`low[child] >= discovery[parent]`. Use membership in a parent mapping,
not `None` as an absent-parent sentinel. List storage permits
O(V+E) time; matrix `neighbors()` scans whole rows, so O(V²) time is
the correct bound there. Materialized neighbors and traversal state
use O(V+E) auxiliary space in the list case and at most O(V²) total
neighbor materialization on a dense matrix. The algorithm must not use
Python recursion and must handle a 12,000-edge list path.

## Implementation order and evidence

First record the P1 backlog priority and this spec in separate reviewed
commits. Before adding a changelog entry, migrate the monolithic Python
graph changelog to ranked shards in its own commit with the repository
doc-shard CLI; the ignored rendered bytes must equal the tracked parent
exactly, with scoped and global compiled shard checks and CI-S20.

Unit tests cover both representations, zero weights, loops, isolates,
disconnected components, deletion/re-add, `None`, equal-`repr` distinct
hashable labels, immutability, and nonmutation. A test-owned unordered
edge set and component counter after vertex deletion form an independent
oracle; it must not call production low-link or derive expectations from
Graph traversal. Exhaust all simple-edge masks of at most five nodes in
both representations and registration orders. Persistent deterministic
node/edge mutation histories and a selectable 256-seed byte corpus must
check after every step, report seed/step on failure, and run fabricated
skipped/stale outcomes through the same acceptance predicate. Execute a
controlled root/low-link mutant and record rejection; restore source.
Run the ordinary Python BUILD, Ruff, MyPy, coverage and a strict
noneditable, offline installed-wheel external consumer. The Windows
BUILD file is recipe evidence only unless executed on Windows.

Run complete-tree scoped/global compiled shards, CI-S20, boundary,
build-tool corpus, and exact-stack human-language corpus checks. The
last currently inherits engram-docs' comment-only failure; a clean
disposable integration with the independently reviewed P0 classifier
may establish only integration evidence. Run normal validated
feature-only and fresh-main combined plans and inspect every optional
job and orphan result. A finite vertex-deletion connectivity encoding
is feasible for SAT, but finite enumeration is not a solver run or
certificate. Exact-source independent review, CI-S19 history/trigger/
private/open-PR checks, fresh warehouse remote verification and a
durable backlog pin precede release. No PR or second queue request is
made while the P0 corpus request is pending.
