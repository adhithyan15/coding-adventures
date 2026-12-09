## 0.1.0

- Initial Dart lane of the tls13-cookie identity: exact
  opaque-vector decoding and encoding under caller limits,
  byte-for-byte retry echo evidence, and the seven-variant
  redacted error type.
- Tests mirror the reference suite (9 tests), add 6 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
