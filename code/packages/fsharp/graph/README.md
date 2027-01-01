# graph

An undirected weighted graph for F# with two interchangeable storage models:
adjacency lists for sparse graphs and adjacency matrices for dense ones.

## What it provides

- `Graph<'T>` with `GraphRepr.AdjacencyList` and `GraphRepr.AdjacencyMatrix`
- weighted undirected edges, including self-loops
- graph, node, and edge property bags for metadata
- traversal algorithms: BFS, DFS, connectivity, components, cycle detection
- a read-only `GraphAlgorithms.isBipartite` query for both representations;
  empty graphs and even cycles return true, while self-loops and odd cycles
  return false. Zero-weight edges count as edges.
- path and tree helpers: shortest path and minimum spanning tree

```fsharp
let graph = Graph<string>(GraphRepr.AdjacencyList)
graph.AddEdge("A", "B", 0.0)
graph.AddEdge("B", "C", 1.0)
let twoColorable = GraphAlgorithms.isBipartite graph // true
```

The query visits every component with an explicit queue. List neighbors are
sorted and matrix neighbors scan rows, so costs depend on the representation.

With Python 3 and `z3-solver==4.15.4.0`, run
`python3 tests/check_finite_sat.py` from this package directory. It compares
two finite color-model encodings for 1,099 edge subsets through four nodes,
including loops. It does not prove the F# implementation or larger graphs.

## Literate source

The implementation is written in the repo's Knuth-style literate format. The
goal is that someone learning graph theory or data-structure tradeoffs can read
[Graph.fs](./Graph.fs) and understand both the code and the design decisions.

## Development

```bash
bash BUILD
```
