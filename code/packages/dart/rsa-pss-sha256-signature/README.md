# coding_adventures_rsa_pss_sha256_signature (Dart)

Bounded SHA-256 RSASSA-PSS signatures: the repository-owned
RSA public operation composed with the fixed SHA-256,
MGF1-SHA-256, 32-byte-salt EMSA-PSS validator. The Dart lane
of the Rust `rsa-pss-sha256-signature` crate.

```dart
try {
  final verified = verifyRsaPssSha256Signature(
    validatedKey,
    signature,
    messageDigest,
    dataBlockScratch,
    RsaPssSha256SignatureLimits(256, 256),
  );
  // `verified` binds the exact key, signature, and digest.
} on RsaPssSha256SignatureError catch (error) {
  // `error.kind` is the redacted failure category.
}
```

## API

- [verifyRsaPssSha256Signature] — verify one exact
  signature (RSAVP1, then the modulus-width prefix gate,
  then the fixed-profile encoded-message validator).
- [VerifiedRsaPssSha256Signature] — the evidence
  (`publicKey`, `signature`, `messageDigest`; the byte
  views alias the caller's inputs).
- [RsaPssSha256SignatureLimits] — the validated
  RSA-modulus and encoded-message ceilings.
- [RsaPssSha256SignatureError] (3 categories) — thrown on
  failure, mirroring the reference's `Result`.
- [RsaPssSha256SignatureLimitsError] (2 categories) —
  thrown for invalid ceilings.

Porting notes: error renderings carry the reference's
`Display` text with the kind `{:?}` spelling embedded (Dart
has a single rendering channel); dependency `{:?}`
spellings transcribe through exhaustive fail-closed
switches (a new dependency kind is a compile error, never
a silent mis-rendering); kinds that would collide across
the SHA-256/384/512 signature lanes carry a
`Sha256Signature` prefix while their spellings stay bare;
the digest must be exactly 32 bytes (`ArgumentError`
otherwise — the reference `[u8; 32]` type guarantees this
statically); the evidence views alias the caller's bytes,
matching the reference borrows.
