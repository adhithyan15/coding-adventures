## 0.1.0

- Initial Dart lane of the ibm704-encoder identity: Type A/B
  builders, convenience encoders, five-byte pack/unpack with
  reserved-nibble enforcement, and the three error types.
- Tests mirror the reference suite (12 tests), add 11 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
