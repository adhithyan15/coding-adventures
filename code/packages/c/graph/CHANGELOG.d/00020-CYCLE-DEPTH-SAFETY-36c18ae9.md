## Cycle depth safety

- `graph_has_cycle` now uses an explicit DFS frame stack, so long paths do not grow the C call stack. It preserves both representations, parent-edge handling, self-loops, zero-weight edges, and the existing false-on-allocation-failure convention.
