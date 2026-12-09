## 0.1.0

- Initial Dart lane of the x509-extended-key-usage identity:
  2.5.29.37 identifier validation, exact-SEQUENCE payload
  decoding, wire-order purpose retention up to the
  64-purpose capacity, and the five-variant redacted error
  type.
- Tests mirror the reference suite (11 tests), add 6 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
