# coding_adventures_tls13_x25519_key_agreement (Dart)

Selected-group-bound TLS 1.3 X25519 execution: the
policy-selected group stays attached to the key-agreement
implementation, every other route is refused before secret
or peer bytes are read, and scalar multiplication delegates
to the X25519 primitive. The Dart lane of the Rust
`tls13-x25519-key-agreement` crate.

```dart
final output = Uint8List(32);
final secret = deriveX25519SharedSecret(
  selectedGroup,
  privateScalar,
  peerKeyExchange,
  output,
);
try {
  // secret.asBytes
} finally {
  secret.dispose(); // wipes output
}
```

## API

- [deriveX25519SharedSecret] — derive one shared secret
  (route, then peer-length, then primitive, then
  secret-length checks; the output is written last).
- [X25519SharedSecret] — the bound secret
  (`selectedGroup`, `asBytes`, `dispose`, `isDisposed`).
- [KeyAgreementError] (3 categories) — thrown on failure,
  mirroring the reference's `Result`.
- [KeyAgreementErrorKind]/
  [UnsupportedSelectedGroup]/[NamedGroupPolicyViolation]/
  [PeerPublicKeyRejected] — the failure categories.

Porting notes: disposal is explicit (Dart has no `Drop`;
  the secret wraps the output in a [ZeroizingBytes] guard,
  so reads after disposal throw [StateError] and disposal
  is idempotent); error renderings carry the reference's
  `Display` text (Dart has a single rendering channel; the
  struct `{:?}` shape is transcribed in the differential
  driver instead); the dependency `{:?}` spellings are
  transcribed through the sealed policy-error type, which
  keeps the switch fail-closed; length violations the
  reference types prevent throw [ArgumentError] after all
  key-agreement checks pass, preserving the reference
  check order.
