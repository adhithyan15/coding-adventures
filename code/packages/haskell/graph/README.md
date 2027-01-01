# graph

Undirected weighted graph package for Haskell with graph, node, and edge
property bags for metadata.

Zero is a valid edge weight. It remains distinct from a missing edge:

```haskell
import Graph

graph = addEdge "A" "B" 0 empty
edgeWeight "B" "A" graph == Right 0  -- True
hasEdge "A" "B" graph                 -- True
```

`removeEdgeProperty "A" "B" "weight"` keeps its separate reset-to-one
behavior. This package currently uses one undirected adjacency-map
representation.

`hasCycle` checks every connected component without changing the graph:

```haskell
path = addEdge "A" "B" 0 (addEdge "B" "C" 2 empty)
hasCycle path  -- False
hasCycle (addEdge "A" "C" 1 path)  -- True: triangle
```

A self-loop is a cycle; an empty graph or isolated vertex has none. Weights
and property bags do not affect the result. The query uses a queue, explicit
parents and a visited set; each vertex and adjacency entry is visited once,
with O(log V) map/set operations and O(V) auxiliary queue/visited entries.

## Development

```bash
bash BUILD
```
