## 0.1.0

- Initial Dart lane of the
  tls13-key-share-retry identity:
  bind retry group selection, the replacement share,
  and the final ServerHello share to exact prior
  evidence (promote after `dart-tls13-key-share` +
  `dart-tls13-named-group-policy` +
  `dart-tls13-supported-groups`).
- Tests mirror the reference suite (9 tests), add 8 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
