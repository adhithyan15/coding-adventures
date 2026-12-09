# coding_adventures_rsa_pkcs1_v1_5_sha512 (Dart)

Exact RFC 8017 PKCS #1 v1.5 SHA-512 encoded-message validation:
`00 01 ff…ff 00 DigestInfo(digest)` with the trailer-derived
boundaries. The Dart lane of the Rust
`rsa-pkcs1-v1-5-sha512` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_rsa_pkcs1_v1_5_sha512/rsa_pkcs1_v1_5_sha512.dart';

final evidence = validateSha512EncodedMessage(encodedMessage, digest);
print(evidence); // ValidatedSha512EncodedMessage
```

## API

- [validateSha512EncodedMessage] — validate one complete
  message against a 64-byte digest (header, padding,
  separator, prefix, and digest, in order).
- [ValidatedSha512EncodedMessage] — opaque fieldless evidence
  (redacted rendering).
- [Sha512EncodedMessageError] ([EncodedMessageTooShort],
  [InvalidBlockHeader], [InvalidPadding], [InvalidSeparator],
  [InvalidDigestInfo], [DigestMismatch]) — thrown on failure,
  mirroring the reference's `Result`.
- [sha512DigestLength]/[sha512DigestInfoLength]/
  [minimumPaddingLength]/[minimumEncodedMessageLength] —
  framing constants (64, 83, 8, 94).

Porting notes: the `[u8; 64]` digest becomes a length-checked
`Uint8List` (wrong lengths throw [ArgumentError]); the
zero-sized evidence becomes a fieldless const class. Error
renderings carry the reference's `Display` text (Dart has a
single rendering channel; both reference renderings carry
exactly the kind).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10 reference
  tests — exact messages, the RFC shape, every short input,
  header/padding/separator/prefix/digest faults, framing
  shifts, and redacted errors.
- **Edge** (`test/edge_test.dart`): 10 tests — exact message
  text, value semantics, digest validation, check ordering,
  all-zero digests, exact minimums, and the prefix table.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — canonical acceptance,
  single-fault detection, short-input reporting, and
  determinism.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build messages
  and digests and the model asserts only-error totality,
  determinism, and exact acceptance.
- **Differential**: 2 × 1,000 generated messages (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
