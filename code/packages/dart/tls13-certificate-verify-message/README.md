# coding_adventures_tls13_certificate_verify_message (Dart)

Exact borrowed TLS 1.3 `CertificateVerify` message-body framing:
the two-byte signature-scheme field plus the length-prefixed
signature vector (RFC 8446 §4.4.3). The Dart lane of the Rust
`tls13-certificate-verify-message` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_tls13_certificate_verify_message/tls13_certificate_verify_message.dart';

final body = Uint8List.fromList([0x08, 0x04, 0x00, 0x03, 0xaa, 0xbb, 0xcc]);
final message = CertificateVerifyMessage.decode(body);
print(message.algorithmWireId.toRadixString(16)); // 804
final output = Uint8List(message.encodedLength);
message.encode(output); // == body
```

## API

- [CertificateVerifyMessage] — the framed body: `decode` an
  exact body, construct with validated fields, read
  [CertificateVerifyMessage.algorithmWireId] /
  [CertificateVerifyMessage.signature] /
  [CertificateVerifyMessage.encodedLength], `encode` into
  caller-owned output (failure-atomic).
- [MessageError] ([TruncatedHeader], [SignatureLengthMismatch],
  [SignatureTooLong], [OutputTooShort]) — thrown on failure,
  mirroring the reference's `Result<_, MessageError>`.
- [headerLength]/[maximumSignatureLength]/[maximumMessageLength]
  — framing constants (4, 65535, 65539).

Porting notes: borrowed slices become `Uint8List` views (never
copies), so aliasing matches the reference; `encode` returns a
view of the bytes written. Diagnostics are byte-exact,
including the redacted `CertificateVerifyMessage { .. }`
rendering.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 8 reference
  tests — exact decode/re-encode, zero and maximum vectors,
  every truncation, length mismatches, oversize rejection,
  failure atomicity, and redacted diagnostics.
- **Edge** (`test/edge_test.dart`): 11 tests — constant pins,
  value semantics, algorithm sweep, borrowed views, offset
  views, encode views, exact-fit output, boundary lengths, and
  length corners.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — codec round-trips, failure
  atomicity at every short length, decode-error determinism,
  and redaction.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes decode as bodies
  and the model asserts only-[MessageError] totality,
  determinism, exact round-trips, and no encode overruns.
- **Differential**: 2 × 1,000 generated bodies (two seeds)
  against the Rust reference through twin drivers, comparing
  decode outcomes, re-encoded bytes, and encode atomicity:
  zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
