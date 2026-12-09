## 0.1.0

- Initial Dart lane of the x509-serial-number identity:
  positive/minimal/20-octet serial decoding over DER ASN.1
  integers, with borrowed values and the three-variant
  redacted error type.
- Tests mirror the reference suite (10 tests), add 12 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
