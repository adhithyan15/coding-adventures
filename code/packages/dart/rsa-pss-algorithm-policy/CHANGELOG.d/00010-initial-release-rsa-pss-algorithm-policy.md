## 0.1.0

- Initial Dart lane of the rsa-pss-algorithm-policy identity:
  explicit allowlist validation with salt ceilings, ordered
  parameter validation, and the redacted error types.
- Tests mirror the reference suite (9 tests), add 5 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
