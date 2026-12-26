## 0.4.0 - property, fuzz and solver-backed tests

- `tests/property.test.ts` checks each contract claim the package meets today on
  400 generated graphs with a fixed seed, against a brute-force reference model
  in `tests/graph-model.ts`: node and edge presence, idempotent `addNode`, node
  and edge removal, reachability of a new edge, agreement of every view,
  cycle exactly when there is no order, valid orders and found cycles, exact
  closures, dependents and affected nodes, independent groups, labeled edges and
  the ASCII table budget. Two negative controls show the runner fails a false
  claim and that the generated graphs include cycles, orders and empty graphs.
- The claims the package does not meet yet (control characters in names, node
  and edge limits, the DOT budget; contract README S1 and S2) are listed in the
  file and left to the contract-conforming implementation package.
- `tests/fuzz.test.ts` runs 4,000 coverage-guided iterations over operation
  sequences on hostile names (empty, control characters, a lone surrogate,
  bidirectional overrides, `__proto__`, long names). It fails on any exception
  other than the package's documented ones, on graph views that disagree, and on
  a raw control character in DOT, Mermaid or ASCII output.
- `tests/sat-order.test.ts` writes "this graph has a topological order" as CNF
  and decides it with `test-bootstrap`'s CDCL solver: satisfiable exactly when
  the graph has no cycle, and still satisfiable when pinned to the order the
  package returned. Negative controls pin a wrong order and drop the
  transitivity clauses.
