---
category: Testing & coverage
---

# Deterministic Go graph queries must sort matrix node candidates before choosing a start

A Go Eulerian-trail implementation used `odds[0]` as the starting vertex
without sorting the odd-degree candidates. `Graph.Nodes()` returns lexical
order for adjacency lists, but matrix insertion order for adjacency matrices.
The same path therefore started at different endpoints after reversed insertion.

The seeded route-parity test caught this before a push. Sorting the candidate
odd vertices before selecting the first repaired the result. When a graph API
promises deterministic lexical choices, derive them explicitly from sorted
candidates; before pushing, test both representations with reversed node and
edge insertion and compare the full output, not just existence.
