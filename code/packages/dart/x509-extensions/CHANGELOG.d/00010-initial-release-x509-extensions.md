## 0.1.0

- Initial Dart lane of the x509-extensions identity: bounded
  RFC 5280 sequences with offset-translated failures and the
  five redacted error kinds.
- Tests mirror the reference suite (10 tests), add 12 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
