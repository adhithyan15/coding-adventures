# coding_adventures_x509_key_usage (Dart)

Allocation-free RFC 5280 key usage decoding: validates the
2.5.29.15 extension identifier, requires the value to be one
exact BIT STRING, and folds the DER named bits into a
normalized mask. The Dart lane of the Rust `x509-key-usage`
crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_key_usage/x509_key_usage.dart';

final decoder = Asn1Decoder(Asn1Limits());
final root = decoder.decodeExact(Uint8List.fromList([
  0x30, 0x0b, 0x06, 0x03, 0x55, 0x1d, 0x0f,
  0x04, 0x04, 0x03, 0x02, 0x07, 0x80,
]));
final usage =
    decodeKeyUsage(decoder, decodeX509Extension(decoder, root));
print(usage.bits); // 1
print(usage.contains(KeyUsageBit.digitalSignature)); // true
```

## API

- [decodeKeyUsage] — decode one generic extension as exact RFC
  5280 Key Usage (wrong extension id rejected before payload
  access; payload must be one exact BIT STRING; empty,
  undefined-bit, and non-minimal named bit strings rejected).
- [KeyUsage] — one validated value with [KeyUsage.contains] and
  the normalized nine-bit [KeyUsage.bits] mask.
- [KeyUsageBit] — the nine defined usages with their mask
  [KeyUsageBit.value].
- [keyUsageOid] — the `2.5.29.15` arc list.
- [KeyUsageError]
  ([KeyUsageErrorKind]: [WrongExtensionId], [Structure],
  [InvalidBitString], [Empty], [UndefinedBit],
  [NonMinimalNamedBitString], plus the byte offset) — thrown on
  failure, mirroring the reference's `Result`.

Porting notes: the shared decoder threads through (limits and
element counts enforced across the outer framing and the inner
value). Structural and bit-string failures keep their kind and
offset exactly like the reference, including the inner framing
kind. Error renderings are byte-exact with the reference's
`Display`, and [KeyUsage.toString] mirrors the derived `Debug`.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10 reference
  tests — per-bit decoding, combination masks, outer
  criticality, wrong-extension-id rejection, exact-BIT-STRING
  enforcement, empty/undefined/non-minimal rejections, malformed
  unused counts and padding, shared limits, and redaction.
- **Edge** (`test/edge_test.dart`): 8 tests — exact message
  text, kind/error/value semantics, OID mismatch shapes, a
  typical CA mask, long-form header offsets, and two-byte
  bit-string forms.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — mask round-trips through minimal
  BIT STRINGs, determinism, offset locality, and redaction.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame extensions and
  the model asserts only-[KeyUsageError] totality (framing and
  generic-extension failures surface unwrapped), determinism,
  and nonzero nine-bit acceptance.
- **Differential**: 2 × 1,000 generated extensions (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes, masks, offsets, and renderings (dep-lane extension
  failures compared by shape): zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
