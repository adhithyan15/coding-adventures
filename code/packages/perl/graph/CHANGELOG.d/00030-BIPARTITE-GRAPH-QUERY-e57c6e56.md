## Bipartite graph query

- Add iterative `is_bipartite` for both undirected representations, including disconnected components, string-key labels, and zero-weight edges. Self-loops and odd cycles return false. Cover the query with independent finite coloring assignments, replay, mutation control, deep paths, and an installed-module consumer (#24457).
