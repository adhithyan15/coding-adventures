## 0.1.0

- Initial Dart lane of the tls13-finished identity:
  suite-bound Finished key derivation with verify-data
  generation and peer verification (promote after
  `dart-tls13-cipher-suite-policy` and
  `dart-tls13-hkdf-label`).
- Tests mirror the reference suite (8 tests), add 8 edge
  tests, 3 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
