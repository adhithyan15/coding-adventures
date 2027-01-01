- Add lazy BFS and DFS iterators with construction-time topology snapshots.
  Both adjacency representations retain the existing eager traversal order,
  reject a missing start synchronously, and ignore mutations after iterator
  construction. BFS uses an indexed queue; direct cases, independent finite
  and replay models, a bounded SAT reachability check, an outside packed
  consumer, and a queue microbenchmark document the behavior and its limits.
