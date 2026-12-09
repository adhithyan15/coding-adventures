## 0.1.0

- Initial Dart lane of the tls13-alpn identity: bounded
  RFC 7301 framing with client offers, decoded lists, fused
  iteration, and server selection binding.
- Tests mirror the reference suite (8 tests), add 11 edge
  tests, 3 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
