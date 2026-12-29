# graph — DT00

Undirected graph with two internal representations (adjacency list and adjacency
matrix) and a suite of classic graph algorithms as pure functions.

This is the foundation of the entire DT series. Every specialised structure
(directed graph, tree, binary tree, heap, trie, …) is a graph with additional
constraints imposed on top.

## What it does

```python
from graph import Graph, GraphRepr, bfs, shortest_path, minimum_spanning_tree

# Build a city graph
g: Graph[str] = Graph()
g.add_node("London", {"kind": "city"})
g.add_edge("London", "Paris", weight=300, properties={"route": "train"})
g.add_edge("London", "Amsterdam", weight=520)
g.add_edge("Paris", "Berlin", weight=878)
g.add_edge("Amsterdam", "Berlin", weight=655)
g.add_edge("Amsterdam", "Brussels", weight=180)

print(g.edge_properties("Paris", "London"))
# → {"route": "train", "weight": 300}

# Breadth-first traversal from London
print(bfs(g, "London"))
# → ['London', 'Paris', 'Amsterdam', 'Berlin', 'Brussels']

# Shortest (cheapest) route London → Berlin
print(shortest_path(g, "London", "Berlin"))
# → ['London', 'Amsterdam', 'Berlin']   (cost 1175 vs 1178 via Paris)

# Minimum spanning tree
for u, v, w in minimum_spanning_tree(g):
    print(f"  {u} — {v}  ({w})")

# Minimum spanning forest covers disconnected graphs and isolates.
from graph import minimum_spanning_forest
forest = minimum_spanning_forest(g)
print(forest.total_weight, forest.components)
```

`minimum_spanning_forest` returns an immutable `MinimumSpanningForest` with
`edges` ordered by weight and endpoint key `(module, qualified type name,
repr)`, all connected `components` (including isolated nodes), and a finite
`total_weight`. Distinct nodes with identical endpoint keys do not have a
universal tie order. Self-loops are ignored after weight validation. Finite
negative weights are supported; non-finite or non-convertible stored weights
and totals that overflow binary64 raise `ValueError`. The existing
`minimum_spanning_tree` remains connected-only and raises `ValueError` when no
spanning tree exists.

## Internal representations

Choose at construction time:

```python
from graph import Graph, GraphRepr

g_list   = Graph(repr=GraphRepr.ADJACENCY_LIST)    # default; O(V+E) space
g_matrix = Graph(repr=GraphRepr.ADJACENCY_MATRIX)  # O(V²) space; O(1) edge lookup
```

Both expose exactly the same public API — every algorithm works on either.

## Optional synchronized owner

`graph.concurrent.ConcurrentGraph` provides a small thread-safe owner for
exact built-in string node IDs. It serializes individual operations with one
lock and returns a detached, mutable `Graph` from `snapshot()` for algorithms
or longer reads:

```python
from graph import ConcurrentGraph, GraphRepr, shortest_path

owner = ConcurrentGraph(GraphRepr.ADJACENCY_LIST)
owner.add_edge("London", "Paris", 300, {"route": "train"})
view = owner.snapshot()
print(shortest_path(view, "London", "Paris"))
```

The owner also provides atomic `neighbors(node)`, `neighbors_weighted(node)`,
and `degree(node)` reads. They require exact built-in string IDs and preserve
ordinary graph missing-node errors. Neighbor sets are immutable; weighted
neighbor maps are detached copies. Matrix zero-weight edges and self-loops
remain visible, with a self-loop counted once by `degree`.

Property bags must be exact dictionaries with exact string keys and immutable
built-in scalar values (`str`, `int`, `float`, `bool`, or `None`). Input maps
are copied. Snapshots are independent from the owner, but callers must
synchronize if sharing a snapshot between threads. `copy.copy(owner)` aliases
the same owner; `copy.deepcopy(owner)` is unsupported. The sequential `Graph`
API remains unchanged. See
[`DT00B-python-concurrent-undirected-graph.md`](../../../specs/DT00B-python-concurrent-undirected-graph.md)
for the profile contract and verification scope.

## Properties

Graphs, nodes, and edges can carry portable property bags:

```python
g.set_graph_property("name", "city-map")
g.add_node("Amsterdam", {"kind": "city"})
g.add_edge("Amsterdam", "Berlin", weight=655, properties={"route": "rail"})

assert g.edge_properties("Berlin", "Amsterdam")["weight"] == 655
```

Property bags are copied on read. Edge weights are also exposed through the
canonical `weight` edge property.

## Weight rules for Python shortest paths

The Python graph container preserves its existing numeric storage behavior:
edges can store finite negative weights, NaN, or infinity. Finite negative
weights remain useful to the Kruskal spanning algorithms. Both MST APIs
preflight all observable edge weights and reject non-finite or
non-binary64-representable values with `ValueError` before selection.

`shortest_path` has a stricter precondition. It scans all graph adjacencies
before doing a search, including disconnected components and self-loops. Every
weight must be nonnegative and finite after conversion to a binary64 float; an
invalid weight raises `ValueError` before a same-node result or missing-endpoint
search. A Python integer too large to convert to a finite float also raises
`ValueError` when it reaches `shortest_path`. Both `add_edge` representations
retain the integer as supplied; the canonical `weight` property update converts
to float and may raise `OverflowError` earlier. For example, a negative edge
can still be stored and used by an MST, but it cannot be passed to Dijkstra
through `shortest_path`.

With valid weights, existing missing-endpoint behavior is retained: a missing
start raises `KeyError`; a missing end returns `[]` in the all-unit BFS branch
and raises `KeyError` in weighted search. Invalid-weight preflight errors take
precedence over those query outcomes.

This validation is read-only. It adds a full graph scan even for a same-node
query: O(V + E) time and O(V) temporary space for an adjacency list, or O(V²)
time and O(V) temporary space for an adjacency matrix. Path-sum arithmetic is
still binary64 and can overflow even when each edge weight is finite. The adjacency-matrix representation stores edge presence separately from
weights, so zero-weight edges work in either representation. Matrix edge
enumeration includes each self-loop once, matching the adjacency-list view.

## Where it fits

```
DT00 graph  ← you are here
     │
     ▼
DT01 directed-graph
     │
     ▼
DT02 tree
     │
    ... (DT03–DT16)
```

## Development

```bash
cd code/packages/python/graph
uv venv .venv --quiet --no-project --clear --python 3.13
uv pip install --python .venv -e .[dev] --quiet
.venv/bin/python -m ruff check src tests
.venv/bin/python -m ruff format --check src tests
.venv/bin/python -m mypy --strict src tests
.venv/bin/python -m pytest tests/ -v
```

`BUILD_windows` provides the same gates through
`.venv\Scripts\python.exe`. Both recipes clear and recreate the package-local
environment, so an immediate repeat is supported.
