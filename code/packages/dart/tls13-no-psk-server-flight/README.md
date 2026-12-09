# coding_adventures_tls13_no_psk_server_flight (Dart)

Bounded TLS 1.3 no-PSK server-flight sequencing: advance
the `EncryptedExtensions`, optional `CertificateRequest`,
`Certificate`, `CertificateVerify`, `Finished` message-type
order. The Dart lane of the Rust
`tls13-no-psk-server-flight` crate.

```dart
final flight = NoPskServerFlight();
final next = flight.accept(Tls13HandshakeType.encryptedExtensions);
```

## API

- [NoPskServerFlight] — the mutable ordering policy
  (`state`, `clientAuthenticationRequested`,
  `isComplete`, `accept`).
- [ServerFlightState] — the six expected positions.
- [ServerFlightError] (2 categories) — thrown on
  failure, mirroring the reference's `Result`.

Porting notes: the error rendering carries the reference's
`Display` text with the kind `{:?}` spelling embedded (Dart
has a single rendering channel); `accept` returns the next
state and throws without mutating on unexpected input,
exactly as in the reference; the flight rendering mirrors
the reference's derived `Debug`.
