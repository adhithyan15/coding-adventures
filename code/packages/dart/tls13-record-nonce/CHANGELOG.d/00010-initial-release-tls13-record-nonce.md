## 0.1.0

- Initial Dart lane of the tls13-record-nonce identity:
  monotonic per-key reservation state, padded-network-order
  XOR derivation into caller storage, and the five-variant
  redacted error type.
- Tests mirror the reference suite (10 tests), add 5 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
