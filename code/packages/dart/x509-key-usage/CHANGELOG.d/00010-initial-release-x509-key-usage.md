## 0.1.0

- Initial Dart lane of the x509-key-usage identity:
  2.5.29.15 identifier validation, exact-BIT-STRING payload
  decoding, normalized nine-bit masks, and the six-variant
  redacted error type.
- Tests mirror the reference suite (10 tests), add 8 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
