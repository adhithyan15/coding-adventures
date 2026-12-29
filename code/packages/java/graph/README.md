# graph

Native Java implementation of the graph package.

This package provides:

- `Graph` for undirected weighted graphs
- graph, node, and edge property bags for metadata
- `Traversals` for reusable BFS/DFS helpers
- graph-specific error types

## Edge identity

An undirected edge is identified by its two complete node labels, regardless
of endpoint order. Labels may contain a NUL character; distinct pairs still
have independent weights and property bags. For example:

```java
Graph graph = new Graph();
graph.addEdge("a", "b\0c", 2.0, Map.of("tag", "first"));
graph.addEdge("a\0b", "c", 3.0, Map.of("tag", "second"));
// Both distinct edges appear in graph.edges().
```

`edges()` returns each undirected edge once. Property reads, writes, and edge
removal accept either endpoint order. Property maps returned to callers are
unmodifiable copies of the map; their contained values are not deep-copied.
