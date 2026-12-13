# coding_adventures_tls_server_identity (Dart)

Bounded RFC 9525 DNS-ID and IP-ID server identity matching. The Dart lane
of the Rust `tls-server-identity` crate: given the reference identity the
client intended to reach and the presented SAN values from a leaf
certificate, it decides whether the certificate names the server. There is
no Common Name input, no socket, and no trust claim — a match only says
the typed SAN values name the reference.

```dart
import 'package:coding_adventures_tls_server_identity/tls_server_identity.dart';

final reference = ReferenceIdentity.parse('api.example.test');
final presented = PresentedIdentities(['api.example.test'], []);
final verified = verifyServerIdentity(reference, presented);
print(verified.kind);
// MatchKind.exactDns
```

## API

- `ReferenceIdentity.parse(input)` parses an IP literal first, else a
  validated DNS name with wildcards rejected. Throws `InvalidReference`.
- `verifyServerIdentity(reference, presented)` returns the
  `VerifiedServerIdentity` (whose `kind` is `exactDns`, `wildcardDns`, or
  `ipAddress`). Invalid presented DNS names are skipped and counted; the
  SAN set over `maxPresentedIdentifiers` (256) throws
  `TooManyPresentedIdentifiers`; no match throws `Mismatch`.
- `IpAddress.tryParse(input)` parses strict dotted quads and RFC 4291
  IPv6 (single `::` compression, embedded final-piece IPv4); `null` on
  any deviation.
- `DnsName`, `PresentedIdentities`, and the address types are snapshots:
  constructors copy buffers in, accessors copy them out.
- `Debug` spellings redact values: reference names render as lengths,
  never contents.

## Deliberate divergences from the reference

- Rust's `Result` becomes throwing (`ReferenceIdentity.parse`,
  `verifyServerIdentity`) or nullable (`IpAddress.tryParse`): idiomatic
  Dart nullability instead of `Option`.
- `std::net::IpAddr` has no pure-Dart counterpart (`InternetAddress`
  lives in `dart:io`, which a pure library cannot import), so
  `IpAddress` is a hand-written value type whose parser transcribes the
  Rust grammar rung-for-rung (probe-verified against `rustc 1.99.1`).
- The reference's `usize` overflow arm (`actual: usize::MAX`) has no
  counterpart: two list lengths cannot overflow a 64-bit `int`.
- Rust `str`-`Debug` escaping is reproduced over an exhaustive
  probe-generated table (every scalar `0x00`–`0x10FFFF`); lone Dart
  surrogates render in the same `\u{...}` numeric form.
