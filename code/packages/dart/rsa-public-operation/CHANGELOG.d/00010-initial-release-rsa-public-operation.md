## 0.1.0

- Initial Dart lane of the rsa-public-operation identity:
  the `EM = S^e mod n` public-key primitive over validated
  X.509 RSA keys under a caller modulus ceiling (promote
  after `dart-x509-rsa-public-key`).
- Tests mirror the reference suite (9 tests), add 6 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
