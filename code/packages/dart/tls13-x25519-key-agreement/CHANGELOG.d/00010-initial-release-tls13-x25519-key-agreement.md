## 0.1.0

- Initial Dart lane of the tls13-x25519-key-agreement
  identity: selected-group-bound X25519 shared-secret
  derivation with explicit disposal (promote after
  `dart-tls13-named-group-policy`).
- Tests mirror the reference suite (5 tests), add 8 edge
  tests, 3 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
