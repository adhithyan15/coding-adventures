## 0.1.0

- Initial Dart lane of the iir-coverage identity: execution
  traces projected through source maps into sorted
  line-coverage reports with per-line IIR hit counts,
  synthetic-position filtering, and exact error displays
  for trace/module skew.
- Tests mirror the full reference suite (16 tests), add 9
  edge tests, 5 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
