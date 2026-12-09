## 0.1.0

- Initial Dart lane of the
  tls13-server-hello-selection identity:
  bind one decoded ServerHello selection to the exact
  decoded ClientHello and its policy-bearing offer
  (promote after `dart-tls13-cipher-suite-offer` +
  `dart-tls13-cipher-suite-policy` +
  `dart-tls13-client-hello-message` +
  `dart-tls13-server-hello-message`).
- Tests mirror the reference suite (6 tests), add 7 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
