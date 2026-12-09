## 0.1.0

- Initial Dart lane of the tls13-extension-block identity:
  bounded decoding of TLS extension vectors with borrowed
  opaque entries in wire order.
- Tests mirror the reference suite (6 tests), add 13 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
