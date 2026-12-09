## 0.1.0

- Initial Dart lane of the x509-basic-constraints identity:
  2.5.29.19 identifier validation, exact cA/path-length
  decoding, and the eight-variant redacted error type.
- Tests mirror the reference suite (12 tests), add 6 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
