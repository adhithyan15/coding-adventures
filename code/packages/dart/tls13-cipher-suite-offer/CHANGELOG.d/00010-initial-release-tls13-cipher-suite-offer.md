## 0.1.0

- Initial Dart lane of the tls13-cipher-suite-offer
  identity: bounded client offer framing with policy-bound
  server selection (promote after
  `dart-tls13-cipher-suite-policy`).
- Tests mirror the reference suite (6 tests), add 9 edge
  tests, 3 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
