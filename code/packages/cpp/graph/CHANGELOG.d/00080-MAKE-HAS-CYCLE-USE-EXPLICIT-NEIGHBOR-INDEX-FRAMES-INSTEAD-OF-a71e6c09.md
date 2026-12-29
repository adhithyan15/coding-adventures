- Make `has_cycle` use explicit neighbor-index frames instead of recursive calls,
  preserving undirected parent-edge and self-loop semantics while keeping
  traversal depth on the heap. Add independent finite union-find and replay
  checks plus a long adjacency-list chain regression.
