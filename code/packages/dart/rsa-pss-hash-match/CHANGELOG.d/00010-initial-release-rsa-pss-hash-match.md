## 0.1.0

- Initial Dart lane of the rsa-pss-hash-match identity: the
  validated sizing policy, whole-comparison matching with no
  position reporting, borrowed equality evidence, and the two
  redacted error types.
- Tests mirror the reference suite (8 tests), add 11 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
