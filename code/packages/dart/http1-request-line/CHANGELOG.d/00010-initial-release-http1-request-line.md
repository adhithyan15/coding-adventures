## 0.1.0

- Initial Dart lane of the http1-request-line identity:
  method and origin-form target validation with borrowed
  views, exact request-line encoding into caller storage, and
  the ten-variant payload-free error type.
- Tests mirror the reference suite (8 tests), add 8 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
