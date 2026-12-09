## 0.1.0

- Initial Dart lane of the
  tls13-server-hello-retry-selection identity:
  bind retry-to-final selection continuity and attach
  the retry key-share transition to exact retained
  messages (promote after `dart-tls13-key-share` +
  `dart-tls13-key-share-retry` +
  `dart-tls13-named-group-policy` +
  `dart-tls13-server-hello-version-selection` +
  `dart-tls13-supported-groups` plus the
  cipher-suite-offer equality follow-up).
- Tests mirror the reference suite (11 tests), add 9 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
