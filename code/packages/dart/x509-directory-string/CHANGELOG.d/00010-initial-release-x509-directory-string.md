## 0.1.0

- Initial Dart lane of the x509-directory-string identity:
  bounded RFC 5280 values with scalar iteration,
  cross-encoding comparison, and eight payload-free errors.
- Tests mirror the reference suite (9 tests), add 10 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
