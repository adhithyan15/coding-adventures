## 0.1.0

- Initial Dart lane of the x509-certificate-version identity:
  explicit-wrapper decoding with v1-default rejection, shared
  decoder limits, and the four-variant redacted error type.
- Tests mirror the reference suite (10 tests), add 9 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
