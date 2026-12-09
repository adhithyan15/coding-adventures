# coding_adventures_x509_rsa_public_key (Dart)

Bounded X.509 RSA public keys: a generic
SubjectPublicKeyInfo is interpreted as `rsaEncryption` with
NULL parameters plus exactly one canonical PKCS #1
`RSAPublicKey`, gated by a caller strength policy. The Dart
lane of the Rust `x509-rsa-public-key` crate.

```dart
final key = validateRsaPublicKey(
  spki,
  RsaPublicKeyPolicy(2048, 4096, [BigInt.from(65537)]),
  Asn1Limits(),
);
```

## API

- [validateRsaPublicKey] — validate one decoded SPKI
  (algorithm gate, key-shape gate, policy gate).
- [ValidatedRsaPublicKey] — the evidence (`modulus`,
  `modulusBits`, `publicExponent`).
- [RsaPublicKeyPolicy] — the validated strength policy.
- [RsaPublicKeyError] (19 categories) — thrown on
  failure, mirroring the reference's `Result`, with a
  payload-local byte offset.
- [RsaPublicKeyPolicyDefinitionError] (5 categories) —
  thrown for invalid policies.
- [rsaEncryptionOid] — the `1.2.840.113549.1.1.1` arcs.

Porting notes: error renderings carry the reference's
`Display` text with the kind `{:?}` spelling embedded (Dart
has a single rendering channel); dependency `{:?}`
spellings transcribe through the dependency error types
(Dart enum names are the Rust variants with a lowercase
initial); kinds that would collide with dependency exports
carry an `Rsa`/`Spki` prefix while their spellings stay
bare; exponents are [BigInt] (the reference `u64`) with
unrepresentable allowlist entries joining the invalid
channel; the validated allowlist is pinned by copying;
bit-length overflow checks are omitted as unreachable on
64-bit targets (the reference arm is equally dead there).
