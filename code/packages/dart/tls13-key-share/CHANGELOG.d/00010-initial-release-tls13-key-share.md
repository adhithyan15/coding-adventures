## 0.1.0

- Initial Dart lane of the
  tls13-key-share identity:
  validate and frame public `KeyShareEntry` values under
  the named-group policy, binding one ServerHello share
  to the exact retained client offer (promote after
  `dart-tls13-named-group-policy`).
- Tests mirror the reference suite (9 tests), add 10 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
