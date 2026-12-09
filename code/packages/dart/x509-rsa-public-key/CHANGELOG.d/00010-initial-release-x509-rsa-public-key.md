## 0.1.0

- Initial Dart lane of the x509-rsa-public-key identity:
  RSA interpretation of generic public-key containers
  under caller strength policy (promote after
  `dart-x509-subject-public-key-info`).
- Tests mirror the reference suite (10 tests), add 10 edge
  tests, 3 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
