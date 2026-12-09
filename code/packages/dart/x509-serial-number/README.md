# coding_adventures_x509_serial_number (Dart)

RFC 5280 certificate serial-number decoding over DER ASN.1
integers: positive, minimal, at most 20 content octets. The Dart
lane of the Rust `x509-serial-number` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_serial_number/x509_serial_number.dart';

final decoder = Asn1Decoder(Asn1Limits());
final element =
    decoder.decodeExact(Uint8List.fromList([0x02, 0x03, 0x01, 0x23, 0x45]));
final serial = decodeX509SerialNumber(element);
print(serial.magnitude); // [1, 35, 69]
```

## API

- [decodeX509SerialNumber] — decode one exact serial-number
  value from a decoded element (sign/zero/length enforced).
- [X509SerialNumber] — the accepted value: borrowed
  [X509SerialNumber.encodedValue] /
  [X509SerialNumber.magnitude] views, [X509SerialNumber.encodedLen],
  and a redacted rendering.
- [X509SerialNumberError] ([X509SerialNumberErrorKind]:
  [Structure], [NotPositive], [TooLong], plus the byte offset)
  — thrown on failure, mirroring the reference's `Result`.
- [maxSerialNumberOctets] — the RFC 5280 content limit (20).

Porting notes: borrowed slices become `Uint8List` views (never
copies). Structural ASN.1 failures keep their kind and offset,
including the inner framing kind. Error and value renderings
are byte-exact with the reference's `Display`/`Debug`,
including the `Structure(Framing(..))` payload spelling.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10 reference
  tests — acceptance, sign-octet stripping, both 20-octet
  bounds, zero/negative/over-long/tag/encoding rejections, the
  caller-limit gate, and redaction.
- **Edge** (`test/edge_test.dart`): 12 tests — exact message
  text, value semantics, the 19-octet bound, long-form header
  offsets, borrowed views, error passthrough, byte-exact
  rendering, and full ASN.1/DER kind spelling tables.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — canonical acceptance, over-long
  rejection, determinism, and redaction.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame DER elements
  and the model asserts only-[X509SerialNumberError] totality
  (framing failures surface unwrapped), determinism, and bound
  enforcement.
- **Differential**: 2 × 1,000 generated elements (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes, values, offsets, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
