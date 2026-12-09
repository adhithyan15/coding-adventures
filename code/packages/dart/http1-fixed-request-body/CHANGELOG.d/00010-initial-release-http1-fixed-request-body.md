## 0.1.0

- Initial Dart lane of the http1-fixed-request-body identity:
  exact body-length evidence, Content-Length field binding,
  and canonical shortest-decimal encoding with the
  payload-free error types.
- Tests mirror the reference suite (12 tests), add 7 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
