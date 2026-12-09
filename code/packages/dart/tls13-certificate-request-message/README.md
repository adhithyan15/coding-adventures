# coding_adventures_tls13_certificate_request_message (Dart)

Bounded TLS 1.3 `CertificateRequest` body decoding: one
length-prefixed opaque request context plus one generic
extension block, validated under caller-owned limits. The
Dart lane of the Rust `tls13-certificate-request-message`
crate.

```dart
final request = decodeCertificateRequest(
  input,
  CertificateRequestLimits(255, ExtensionBlockLimits(16384, 16)),
);
```

## API

- [decodeCertificateRequest] — decode one exact body
  (context framing, then extension delegation, then the
  nonempty requirement).
- [CertificateRequest] — the decoded body (`encodedBody`,
  `context`, `extensions`).
- [CertificateRequestLimits] — the validated ceilings
  (`maxContextLength`, `extensionLimits`).
- [CertificateRequestError] (6 categories) — thrown on
  failure, mirroring the reference's `Result`.
- [maxCertificateRequestContextLength] — the wire width
  (255 bytes).

Porting notes: error renderings carry the reference's
`Display` text with the kind `{:?}` spelling embedded (Dart
has a single rendering channel; the struct `{:?}` shape is
transcribed in the differential driver instead); borrows
alias the input without copying (identity-pinned); negative
ceilings join the invalid-limits channel; the dependency
`{:?}` spellings are transcribed through the dependency
error enum, which keeps the switch fail-closed.
