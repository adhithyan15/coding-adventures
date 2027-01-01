## Unreleased — detect cycles in undirected graphs

- Add an iterative, read-only `hasCycle` query for the existing undirected
  graph. Explicit parent tracking distinguishes reverse edges from cycles;
  self-loops and zero-weight cycle edges remain detectable.
- Verify direct cases, all 1,099 loop-inclusive presence masks on up to four
  labels, seeded mutation histories, a wrong-result control, deep traversal,
  and a bounded SAT cross-check of an independent cycle oracle.
