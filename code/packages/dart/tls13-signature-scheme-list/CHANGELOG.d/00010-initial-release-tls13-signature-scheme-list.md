## 0.1.0

- Initial Dart lane of the tls13-signature-scheme-list
  identity: bounded RFC 8446 section 4.2.3 framing with the
  borrowed value, exact-size fused iterator, and six
  payload-free errors.
- Tests mirror the reference suite (6 tests), add 11 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
