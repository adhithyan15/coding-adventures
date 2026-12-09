## 0.1.0

- Initial Dart lane of the tls13-handshake identity:
  allocation-free TLS 1.3 handshake-message framing
  (zero dependencies; unblocks the no-psk-server-flight
  and reviewed-path cones).
- Tests mirror the reference suite (8 integration tests
  plus the uint24 unit test, mirrored behaviorally), add 7
  edge tests, 2 seeded property tests over the in-lane
  `pbt` package, and a 2,000-iteration campaign over the
  in-lane `fuzz` package; 100% line coverage with all
  branches hit.
