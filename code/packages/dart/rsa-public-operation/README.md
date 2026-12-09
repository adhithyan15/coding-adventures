# coding_adventures_rsa_public_operation (Dart)

Bounded RSA public-key operation: the `EM = S^e mod
n` primitive over a validated X.509 RSA public key, with
a caller-owned ceiling on the modulus width. The Dart
lane of the Rust `rsa-public-operation` crate.

```dart
final recovered = recoverEncodedMessage(
  validatedKey,
  signature,
  RsaPublicOperationLimits(512),
);
```

## API

- [recoverEncodedMessage] — run the primitive
  (ceiling gate, length gate, range gate, then
  square-and-multiply).
- [ValidatedRsaPublicKey] (from
  `coding_adventures_x509_rsa_public_key`) — the validated
  key evidence.
- [RsaPublicOperationLimits] — the validated modulus
  ceiling.
- [RsaPublicOperationError] (3 categories) — thrown on
  failure, mirroring the reference's `Result`.
- [RsaPublicOperationLimitsError] (1 category) — thrown
  for an invalid ceiling.

Porting notes: error renderings carry the reference's
`Display` text with the kind `{:?}` spelling embedded (Dart
has a single rendering channel); negative ceilings join
the zero channel (the reference `usize` cannot express
them); the validated key keeps its existing dependency
shape (no re-validation at this layer); the exponentiation
is ordinary square-and-multiply with a quadratic
remainder, matching the reference's small-input posture
rather than a constant-time ladder.
