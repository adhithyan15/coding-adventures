## 0.1.0

- Initial Dart lane of the
  tls13-inner-plaintext identity:
  allocation-free inner-plaintext framing with
  reverse padding scans (promote after
  `dart-tls13-record`).
- Tests mirror the reference suite (10 tests), add 9 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
