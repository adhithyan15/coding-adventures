## 0.1.0

- Initial Dart lane of the tls13-server-name identity: bounded
  DNS validation, exact single-`host_name` decoding and
  encoding, empty-acknowledgement checks, and the redacted
  error type.
- Tests mirror the reference suite (6 tests), add 8 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
