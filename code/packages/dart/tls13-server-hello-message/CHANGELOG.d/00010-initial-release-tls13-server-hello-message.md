## 0.1.0

- Initial Dart lane of the
  tls13-server-hello-message identity:
  decode one exact already-delimited ServerHello body,
  classifying the HelloRetryRequest sentinel and
  retaining all fields as borrows (promote after
  `dart-tls13-extension-block`).
- Tests mirror the reference suite (8 tests), add 10 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
