## Cycle depth safety

- Detect cycles with an explicit DFS stack, so deep paths do not exhaust the
  process stack. This preserves undirected parent-edge, self-loop, and
  zero-weight-edge behavior in both graph representations.
