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

`isBipartite` checks every connected component without changing the graph:

```haskell
path = addEdge "A" "B" 0 (addEdge "B" "C" 2 empty)
isBipartite path  -- True
isBipartite (addEdge "A" "C" 1 path)  -- False: odd cycle
```

An isolated vertex and the empty graph are bipartite. A self-loop is not.
Weights and property bags do not affect the result. The query uses a queue
and explicit colors; each vertex and adjacency entry is visited once, with
O(log V) map operations and O(V) auxiliary queue/color entries.

## Development

```bash
bash BUILD
```
