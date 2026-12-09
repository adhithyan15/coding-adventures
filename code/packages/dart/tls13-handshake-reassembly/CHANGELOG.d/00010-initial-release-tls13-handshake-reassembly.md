## 0.1.0

- Initial Dart lane of the tls13-handshake-reassembly
  identity: bounded retention of one handshake message
  across authenticated record-content fragments (promote
  after `dart-tls13-handshake`).
- Tests mirror the reference suite (12 tests; the drop
  test has no Dart equivalent and is documented as such),
  add 6 edge tests, 2 seeded property tests over the
  in-lane `pbt` package, and a 2,000-iteration campaign
  over the in-lane `fuzz` package; 100% line coverage with
  all branches hit.
