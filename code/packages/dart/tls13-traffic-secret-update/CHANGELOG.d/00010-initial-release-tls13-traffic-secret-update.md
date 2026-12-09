## 0.1.0

- Initial Dart lane of the tls13-traffic-secret-update
  identity: fixed-memory `HKDF-Expand-Label` updates with
  the protocol-fixed label (promote after
  `dart-tls13-hkdf-label`).
- Tests mirror the reference suite (7 tests), add 8 edge
  tests, 3 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
