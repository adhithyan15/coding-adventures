## 0.1.0

- Initial Dart lane of the lang-refined-types identity: the
  Kind hierarchy, VarId/CmpOp, the Predicate algebra (smart
  constructors, simplify, canonicalise with total order and
  canonical hashing, lowering to constraint-core), and
  RefinedType, with verbatim display strings.
- Tests mirror the full reference suite (41 tests), add 32 edge
  tests, 5 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line, branch, and function coverage.
