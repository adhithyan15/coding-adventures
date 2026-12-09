## 0.1.0

- Initial Dart lane of the http1-response-head identity:
  strict status-line and header parsing with borrowed views,
  exact head/tail splits, and the fifteen-variant payload-free
  error type.
- Tests mirror the reference suite (9 tests), add 7 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
