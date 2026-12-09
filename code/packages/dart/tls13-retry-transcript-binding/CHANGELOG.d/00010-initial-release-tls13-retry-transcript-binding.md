## 0.1.0

- Initial Dart lane of the
  tls13-retry-transcript-binding identity:
  compose the exact selected retry transcript from
  four retained decoded messages (promote after
  `dart-tls13-server-hello-retry-selection` +
  `dart-tls13-transcript`).
- Tests mirror the reference suite (3 tests), add 4 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
