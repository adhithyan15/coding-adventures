# coding_adventures_x509_subject_public_key_info (Dart)

Generic RFC 5280 SubjectPublicKeyInfo values: the
algorithm-plus-key-bit-string container with borrowed
contents, and nothing else. The Dart lane of the Rust
`x509-subject-public-key-info` crate.

```dart
final decoder = Asn1Decoder();
final value = decodeX509SubjectPublicKeyInfo(
  decoder,
  decoder.decodeExact(encoded),
);
```

## API

- [decodeX509SubjectPublicKeyInfo] — decode one generic
  sequence (algorithm, then key, then the no-trailing rule).
- [X509SubjectPublicKeyInfo] — the decoded value
  (`contents`, `algorithm`, `subjectPublicKey`).
- [X509SubjectPublicKeyInfoError] (6 categories) — thrown
  on failure, mirroring the reference's `Result`, with a
  byte offset local to the value.

Porting notes: error renderings carry the reference's
`Display` text with the kind `{:?}` spelling embedded (Dart
has a single rendering channel); the dependency `{:?}`
spellings are transcribed through the dependency error
types (the sealed/enum switches keep transcription
fail-closed; Dart enum names are the Rust variants with a
lowercase initial); values borrow decoder views without
copying; offsets follow the reference's additive framing
rule exactly.
