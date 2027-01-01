## Unreleased — check graph bipartiteness

- Add an iterative, read-only `isBipartite` query for the existing undirected
  graph. It colors every component and rejects odd cycles and self-loops while
  retaining zero-weight edges as edges.
- Verify direct cases, all 1,099 loop-inclusive presence masks on up to four
  labels, seeded mutation histories, a wrong-result control, deep traversal,
  and a bounded SAT cross-check of the independent coloring oracle.
