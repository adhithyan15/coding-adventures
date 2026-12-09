## 0.1.0

- Initial Dart lane of the rsa-pkcs1-v1-5-sha256 identity:
  trailer-derived encoded-message validation with the
  fixed-prefix match, whole-digest reduction, opaque
  evidence, and the six-variant redacted error type.
- Tests mirror the reference suite (10 tests), add 10 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
