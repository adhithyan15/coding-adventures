## 0.1.0

- Initial Dart lane of the iir-coverage-json identity: a
  dependency-free writer rendering line-coverage reports as
  compact v1-schema JSON with injection-proof string
  escaping.
- Tests mirror the full reference suite (10 tests), add 4
  edge tests, 5 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
