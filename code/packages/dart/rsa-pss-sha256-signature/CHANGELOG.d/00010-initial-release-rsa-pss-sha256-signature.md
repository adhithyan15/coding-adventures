## 0.1.0

- Initial Dart lane of the rsa-pss-sha256-signature identity:
  the RSA public operation composed with the fixed SHA-256 /
  MGF1-SHA-256 / 32-byte-salt EMSA-PSS validator (promote
  after `dart-rsa-pss-sha256` + `dart-rsa-public-operation`).
- Tests mirror the reference suite (7 tests), add 7 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
