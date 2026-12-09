## 0.1.0

- Initial Dart lane of the
  tls13-certificate-message identity:
  decode one exact already-delimited Certificate body
  into borrowed context and entry slices (zero
  dependencies).
- Tests mirror the reference suite (7 tests), add 8 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
