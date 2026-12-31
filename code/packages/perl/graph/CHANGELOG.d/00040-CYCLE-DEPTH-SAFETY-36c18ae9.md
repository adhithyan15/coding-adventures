## Cycle depth safety

- Replace the recursive undirected `has_cycle` traversal with explicit depth-first frames while preserving sorted neighbors, parent edges, zero-weight edges, self-loops, and disconnected components. Verify the old bounded deep-path warning is absent with the same driver, plus independent finite union-find, replay, mutation control, and installed-module checks (#24458).
