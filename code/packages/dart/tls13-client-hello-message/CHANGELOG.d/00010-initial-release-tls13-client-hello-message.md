## 0.1.0

- Initial Dart lane of the
  tls13-client-hello-message identity:
  decode one exact RFC 8446 section 4.1.2 ClientHello
  body, retaining random, session ID, cipher suites, and
  the extension block as borrows (promote after
  `dart-tls13-extension-block`).
- Tests mirror the reference suite (9 tests), add 11 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
