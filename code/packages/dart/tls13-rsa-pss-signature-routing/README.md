# coding_adventures_tls13_rsa_pss_signature_routing (Dart)

Policy-bound TLS 1.3 RSA-PSS signature routing: match the
`CertificateVerify` wire ID against an authorized scheme,
then route the typed digest, validated key, signature,
scratch, and limits to the fixed SHA-256, SHA-384, or
SHA-512 RSASSA-PSS verifier. The Dart lane of the Rust
`tls13-rsa-pss-signature-routing` crate.

```dart
try {
  final verified = verifyTls13RsaPssSignature(
    authorizedScheme,
    message,
    publicKey,
    digest,
    dataBlockScratch,
    limits,
  );
  // `verified` binds the scheme, message, key, and digest.
} on Tls13RsaPssSignatureRoutingError catch (error) {
  // `error.kind` is the redacted failure category.
}
```

## API

- [verifyTls13RsaPssSignature] — route one authorized
  signature (wire-ID gate, digest-profile gate,
  limits-profile gate, then the fixed verifier).
- [RsaPssMessageDigest] — one exact caller-computed
  digest ([Sha256MessageDigest], [Sha384MessageDigest],
  [Sha512MessageDigest]).
- [Tls13RsaPssSignatureLimits] — one fixed verifier's
  validated limits ([Tls13Sha256SignatureLimits],
  [Tls13Sha384SignatureLimits],
  [Tls13Sha512SignatureLimits]).
- [VerifiedTls13RsaPssSignature] — the evidence
  ([VerifiedTls13RsaPssSha256Signature],
  [VerifiedTls13RsaPssSha384Signature],
  [VerifiedTls13RsaPssSha512Signature]).
- [RsaPssSignatureProfile] — the fixed profile
  (`sha256`, `sha384`, `sha512`).
- [Tls13RsaPssSignatureRoutingError] (6 categories) —
  thrown on failure, mirroring the reference's `Result`.

Porting notes: the routing checks read wire ID, then
digest profile, then limits profile — the same kinds in
the same order as the reference, with the scheme switch
first so every arm stays reachable (the reference's
fallback arm is provably unreachable); the three route
structs extend the sealed evidence class directly so
downcasts read as in the reference, and their rendering is
the enum form (the only observed one); digests reject
wrong lengths with [ArgumentError] (the reference types
guarantee this statically); nested `{:?}` spellings
transcribe through exhaustive fail-closed switches.
