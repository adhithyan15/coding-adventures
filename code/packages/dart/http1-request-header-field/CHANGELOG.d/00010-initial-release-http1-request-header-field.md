## 0.1.0

- Initial Dart lane of the http1-request-header-field
  identity: token-name and narrow-value validation with
  borrowed views, exact `name: value` CRLF encoding into
  caller storage, and the nine-variant payload-free error
  type.
- Tests mirror the reference suite (7 tests), add 7 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
