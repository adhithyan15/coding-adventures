## 0.1.0

- Initial Dart lane of the
  x509-subject-public-key-info identity: generic
  algorithm-plus-key decoding (promote after
  `dart-x509-algorithm-identifier`).
- Tests mirror the reference suite (10 tests), add 6 edge
  tests, 3 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
