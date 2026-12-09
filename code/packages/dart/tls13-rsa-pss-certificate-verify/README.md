# coding_adventures_tls13_rsa_pss_certificate_verify (Dart)

Bound TLS 1.3 RSA-PSS `CertificateVerify`: hash one exact
framed signed input under the authorized scheme, then verify
the decoded signature against only that retained hash
evidence. The Dart lane of the Rust
`tls13-rsa-pss-certificate-verify` crate.

```dart
final hashed = hashTls13CertificateVerifyInput(authorizedScheme, input);
try {
  final verified = verifyTls13RsaPssCertificateVerify(
    hashed,
    message,
    publicKey,
    dataBlockScratch,
    limits,
  );
  // `verified` binds the hashed input and the routed evidence.
} on Tls13RsaPssCertificateVerifyError catch (error) {
  // `error.kind` is the redacted failure category.
}
```

## API

- [hashTls13CertificateVerifyInput] — hash one exact
  framed input with the authorized scheme's fixed hash
  (infallible: inputs are far below the hash bounds).
- [verifyTls13RsaPssCertificateVerify] — verify one
  decoded signature against retained hash evidence only.
- [HashedTls13CertificateVerifyInput] — the retained
  evidence (`authorizedScheme`, `input`, `digest()`).
- [VerifiedTls13RsaPssCertificateVerify] — the verdict
  (`hashedInput`, `signature`).
- [Tls13RsaPssCertificateVerifyError] (1 category) —
  thrown on failure, mirroring the reference's `Result`.

Porting notes: hashing is infallible (no error channel,
exactly as in the reference); the retained digest is
owned bytes re-wrapped per call, and the routing digest
borrows them, matching the reference lifetimes; the error
rendering carries the reference's `Display` text with the
kind `{:?}` spelling embedded (Dart has a single
rendering channel); nested `{:?}` spellings transcribe
through exhaustive fail-closed switches.
