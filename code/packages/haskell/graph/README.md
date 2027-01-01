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

## Development

```bash
bash BUILD
```
