# Elixir Graph

`CodingAdventures.Graph` is an immutable undirected weighted graph with adjacency-list and adjacency-matrix representations. Nodes are string keys. The public facade delegates to the graph implementation and returns updated graphs from edit operations.

```elixir
alias CodingAdventures.Graph

{:ok, graph} = Graph.new() |> Graph.add_edge("a", "b", 0.0)
Graph.is_bipartite?(graph) # => true

{:ok, odd} = Graph.add_edge(graph, "a", "a", 0.0)
Graph.is_bipartite?(odd)   # => false
```

`is_bipartite?/1` colors every connected component iteratively. Isolated vertices and zero-weight edges count normally; self-loops and odd cycles make the answer false. The query does not change the graph. The list representation walks its adjacency and sorts returned neighbors; the matrix representation scans rows, so a query on a matrix can cost O(V²) plus sorting.

Run `mix deps.get && mix test --cover` in this package. The package has no external Mix dependencies.
