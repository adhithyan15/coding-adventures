## 0.1.0

- Initial Dart lane of the constraint-vm identity: the executor
  (single-instruction dispatch, scope stack with assertion-count
  pairing, reset), output collection, resource limits, the
  check-sat/get-model conveniences, and the fluent program
  builder, with verbatim error texts.
- Tests mirror the full reference suite (24 unit + 9 QF_BV
  integration tests with the vendored 15-file corpus), add 22
  edge tests, 3 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line, branch, and function coverage.
