## Unreleased - bipartite query

- Added read-only iterative two-color query for both F# graph representations, including disconnected components, zero-weight edges, and self-loops.
- Added finite independent coloring checks, seeded mutation replay, a wrong-result control, deep paths, and observable metadata preservation.
- Added an optional bounded SAT cross-check of the finite coloring model; it does not prove F# source or unbounded graphs.
