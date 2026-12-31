## Bipartite query

- Add an iterative `isBipartite<T>(Graph<T>)` query for both graph
  representations. It uses graph node equality, treats zero-weight edges as
  present, and rejects self-loops and odd cycles in any component.
