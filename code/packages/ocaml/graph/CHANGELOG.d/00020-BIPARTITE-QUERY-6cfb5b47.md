## Bipartite query

- Add an iterative, read-only `Make(Node).is_bipartite` query. It uses
  `Node.compare` identity across all components and both representations,
  counts zero-weight edges, and rejects self-loops and odd cycles.
