## 0.1.0

- Initial Dart lane of the tls-server-identity crate:
  `ReferenceIdentity.parse` / `verifyServerIdentity` /
  `IpAddress.tryParse` with bounded RFC 9525 DNS-ID and IP-ID matching
  (`lib/src/tls_server_identity.dart`). Parsers transcribe the Rust
  grammar rung-for-rung (strict dotted quads, single `::` compression,
  final-piece-only embedded IPv4, IPv6 longest-run display with
  dotted v4-mapped form), all probe-verified against `rustc 1.99.1`;
  `str`-`Debug` escaping replays over an exhaustive probe-generated
  table of every scalar `0x00`–`0x10FFFF`.
- Tests mirror the reference suite (all 15 tests), 26 port-specific
  example tests (parse edges, display, escapes, snapshots, error
  spellings), 8 seeded property tests over the in-lane `pbt` package,
  and a 2,000-iteration hostile fuzz campaign over the in-lane `fuzz`
  package; 100% line and function coverage.
