## 0.1.0

- Initial Dart lane of the
  tls13-extension-context-policy identity:
  decide which TLS 1.3 extensions may appear in which
  handshake message (RFC 8446 section 4.2) and bind
  server response extensions back to the ClientHello
  offer, by exact type equality only (promote after
  `dart-tls13-extension-block`).
- Tests mirror the reference suite (8 tests), add 8 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
