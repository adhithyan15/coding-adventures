# Changelog

## Unreleased

- Scope built-in coverage to all emitted graph sources, verify their source maps and report inventory, and enforce 95% line and branch coverage without counting linked dependencies.

- Reject negative and non-finite edge weights atomically on insertion and canonical weight updates.

- Use the public disjoint-set package for Kruskal cycle checks.

- Added graph, node, and edge property bags with canonical `weight` edge metadata.

## 0.1.0

- Initial TypeScript port of the DT00 undirected graph package
- Added adjacency-list and adjacency-matrix representations
- Added BFS, DFS, connected-components, shortest-path, and MST algorithms
