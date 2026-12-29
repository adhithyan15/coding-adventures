- `shortest_path` now validates every stored edge weight before choosing a
  search strategy or taking the same-node shortcut. Negative, non-finite, and
  non-binary64-representable weights raise `ValueError` when retained by the
  graph and passed to the algorithm; graph storage and finite-negative MST
  behavior are preserved.

