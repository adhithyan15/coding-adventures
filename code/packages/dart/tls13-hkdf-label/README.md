# coding_adventures_tls13_hkdf_label (Dart)

Bounded, allocation-free TLS 1.3 `HKDF-Expand-Label` and
`Derive-Secret` composition: the RFC 8446 `HkdfLabel`
serialization plus PRK-bound fixed-memory expansion. The
Dart lane of the Rust `tls13-hkdf-label` crate.

```dart
final prk = hkdfExtractFixed(salt, ikm, FixedHkdfHash.sha256);
try {
  deriveSecretFromTranscriptHashFixed(
    prk,
    label,
    transcriptHash,
    output,
  );
} finally {
  prk.dispose();
}
```

## API

- [HkdfLabel] — validated framing inputs (`outputLength`,
  `label`, `context`, `encodedLength`, `encode`).
- [hkdfExpandLabelFixed] — expand through a framed label.
- [deriveSecretFromTranscriptHashFixed] — derive one
  Hash.length secret from a transcript hash.
- [HkdfLabelError] (4 categories),
  [HkdfExpandLabelError]/[OutputLengthTooLarge]/
  [FramingError]/[ExpandError], [DeriveSecretError]/
  [TranscriptHashLengthMismatch]/[OutputLengthMismatch]/
  [DeriveExpandError] — thrown on failure, mirroring the
  reference's `Result` chains.
- [tls13LabelPrefix]/[minLabelLength]/[maxLabelLength]/
  [maxContextLength]/[maxEncodedLength] — the RFC bounds.

Porting notes: error renderings carry the reference's
`Display` text with the same composition (Dart has a single
rendering channel; the `{:?}` shapes are transcribed in the
differential driver instead, and `Error::source` has no
Dart counterpart); the maximum-size info buffer shares a
capacity-free encode core with the checked public method
(the checked translation there would be dead); output
lengths outside `u16` throw [ArgumentError]; the borrowed
label and context are public metadata and alias the inputs;
the versioned `cases.json` corpus is vendored under
`test/fixtures` and replayed (the Python oracle that
derives it is not ported).
