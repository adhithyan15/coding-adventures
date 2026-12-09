# coding_adventures_tls13_certificate_verify_input (Dart)

Exact TLS 1.3 `CertificateVerify` signed-input framing: the
role context, 64 space bytes, one zero byte, and the
handshake transcript hash, written into caller memory. The
Dart lane of the Rust `tls13-certificate-verify-input`
crate.

```dart
final input = buildCertificateVerifyInput(
  CertificateVerifyRole.server,
  TranscriptHashAlgorithm.sha256,
  transcriptHash,
  output,
);
```

## API

- [buildCertificateVerifyInput] — frame the exact
  content to hash and sign (hash-length gate, capacity
  gate, then the fill; extra capacity stays untouched).
- [CertificateVerifyInput] — the validated borrowed
  input (`role`, `transcriptHashAlgorithm`, `asBytes`;
  the view aliases the caller's output).
- [CertificateVerifyRole] (`server`, `client`) — the
  endpoint, with its exact `context` bytes.
- [TranscriptHashAlgorithm] (`sha256`, `sha384`) —
  length metadata (`outputLength`, `inputLength`).
- [InputError] (2 categories) — thrown on failure,
  mirroring the reference's `Result`.
- [signaturePadLength], [serverContext],
  [clientContext], [sha256InputLength],
  [sha384InputLength], [maximumInputLength] — the exact
  public lengths and context bytes.

Porting notes: the error enum carries the reference's
`Display` text (Dart has a single rendering channel);
the input rendering mirrors the reference's manual
`Debug` (role and algorithm only — never the bytes);
the framed view aliases the caller's output while the
transcript hash is copied in, matching the reference.
