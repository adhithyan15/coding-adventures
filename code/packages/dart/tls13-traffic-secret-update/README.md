# coding_adventures_tls13_traffic_secret_update (Dart)

Fixed-memory TLS 1.3 traffic-secret update derivation: each
application traffic secret advances through
`HKDF-Expand-Label` with the protocol-fixed `"traffic upd"`
label and empty context. The Dart lane of the Rust
`tls13-traffic-secret-update` crate.

```dart
final output = ZeroizingBytes(Uint8List(hashLen));
try {
  deriveNextTrafficSecret(currentSecret, output.bytes);
  // ... import output.bytes into a fresh HkdfPrk ...
} finally {
  output.dispose();
}
```

## API

- [deriveNextTrafficSecret] — derive the immediately
  following secret (exact-length gate, then expansion).
- [TrafficSecretUpdateError]/
  [UpdateOutputLengthMismatch]/[UpdateDerivationError] —
  thrown on failure, mirroring the reference's `Result`.

Porting notes: the fixed label and context are unreachable
framing failures, so no `Derivation` translation is
reachable either (proven in a comment; the variant still
exists for the composed error contract); error renderings
carry the reference's `Display` text (Dart has a single
rendering channel; the `{:?}` spellings are transcribed in
the differential driver instead, and `Error::source` has no
Dart counterpart); the current secret is borrowed
unchanged; a disposed secret fails through the
dependency's [StateError].
