## Iterative Go cycle traversal

- Replace recursive `HasCycle` DFS with explicit frames that retain parent presence and a neighbor cursor, preserving empty-string labels and self-loop behavior.
- Validate a 100,000-node adjacency-list path, closure edge, disconnected loop, and existing exhaustive raw DSU, seeded and native fuzz campaigns.
