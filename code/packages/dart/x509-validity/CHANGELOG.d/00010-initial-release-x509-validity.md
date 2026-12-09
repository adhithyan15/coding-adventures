## 0.1.0

- Initial Dart lane of the x509-validity identity: bounded
  RFC 5280 sequences with offset-translated failures, the
  seven redacted error kinds, and inclusive-endpoint
  classification.
- Tests mirror the reference suite (10 tests), add 10 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
