## 0.1.0

- Initial Dart lane of the iir-coverage-lcov identity: a
  dependency-free writer rendering line-coverage reports in
  lcov info-file format with injection-proof path
  sanitisation.
- Tests mirror the full reference suite (11 tests), add 6
  edge tests, 5 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
