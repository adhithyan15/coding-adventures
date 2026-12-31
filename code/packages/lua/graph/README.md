# lua/graph - Graph (DT00)

An undirected weighted graph implementation in pure Lua with both adjacency-list
and adjacency-matrix storage, plus the core DT00 algorithms.

## API

```lua
local graph = require("coding_adventures.graph")
local Graph = graph.Graph
local GraphRepr = graph.GraphRepr

local g = Graph.new({ repr = GraphRepr.ADJACENCY_LIST })
g:add_edge("London", "Paris", 300)
g:add_edge("London", "Amsterdam", 520)
g:set_node_property("London", "kind", "city")

local path = graph.shortest_path(g, "London", "Paris")
local mst = graph.minimum_spanning_tree(g)
local bipartite = graph.is_bipartite(g)
```

## Exports

- `Graph`
- `GraphRepr`
- graph, node, and edge property bag methods on `Graph`
- `bfs(graph, start)`
- `dfs(graph, start)`
- `is_connected(graph)`
- `connected_components(graph)`
- `has_cycle(graph)`
- `is_bipartite(graph)` — checks every component with iterative two-coloring;
  empty graphs and even cycles return true, while self-loops and odd cycles
  return false. Zero-weight edges count as edges. A failed neighbor lookup
  returns `nil, err`.
- `shortest_path(graph, start, goal)`
- `minimum_spanning_tree(graph)`

## Optional finite SAT check

With Python 3 and `z3-solver==4.15.4.0`, run `python3 tests/check_finite_sat.py`
from this package directory. It compares an independent Boolean coloring SAT
encoding with exhaustive assignments for 1,099 undirected edge subsets
through four vertices, including loops. This is bounded model evidence, not a
proof of the Lua implementation or unbounded graphs.
