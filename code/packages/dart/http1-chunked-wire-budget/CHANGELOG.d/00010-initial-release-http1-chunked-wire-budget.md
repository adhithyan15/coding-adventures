## 0.1.0

- Initial Dart lane of the http1-chunked-wire-budget
  identity: exact-ceiling cumulative wire accounting with
  consumed-and-replaced budgets and the three-variant
  payload-free error type.
- Tests mirror the reference suite (7 tests), add 5 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
