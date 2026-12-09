# coding_adventures_x509_basic_constraints (Dart)

Allocation-free RFC 5280 basic constraints decoding: validates
the 2.5.29.19 extension identifier and decodes the exact cA flag
with its optional path length constraint. The Dart lane of the
Rust `x509-basic-constraints` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_basic_constraints/x509_basic_constraints.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';

final decoder = Asn1Decoder(Asn1Limits());
final root = decoder.decodeExact(Uint8List.fromList([
  0x30, 0x0f, 0x06, 0x03, 0x55, 0x1d, 0x13,
  0x04, 0x08, 0x30, 0x06, 0x01, 0x01, 0xff, 0x02, 0x01, 0x03,
]));
final constraints = decodeBasicConstraints(
    decoder, decodeX509Extension(decoder, root));
print(constraints.isCa); // true
print(constraints.pathLenConstraint?.signedBytes); // [3]
```

## API

- [decodeBasicConstraints] — decode one generic extension as
  exact RFC 5280 Basic Constraints (wrong extension id
  rejected before payload access; the default empty SEQUENCE,
  exact cA flag, optional path length, and no trailing
  elements enforced).
- [BasicConstraints] — one validated value with [isCa] and
  the optional [pathLenConstraint] integer.
- [basicConstraintsOid] — the `2.5.29.19` arc list.
- [BasicConstraintsError]
  ([BasicConstraintsErrorKind]: [WrongExtensionId],
  [Structure], [InvalidCa], [EncodedDefaultCa],
  [InvalidPathLen], [NegativePathLen], [PathLenWithoutCa],
  [TrailingElement], plus the byte offset) — thrown on
  failure, mirroring the reference's `Result`.

Porting notes: the shared decoder threads through (limits and
element counts enforced across the outer framing, the inner
value, and every child). Structural failures keep their kind
and offset exactly like the reference, including the
framing/child offset split for malformed children and the
inner framing kind. Error renderings are byte-exact with the
reference's `Display`.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 12 reference
  tests — default/cA forms, outer criticality, path lengths
  (including over-u64), wrong-extension-id rejection,
  exact-SEQUENCE enforcement, encoded-default and
  path-without-cA rejections, negative/malformed path lengths,
  invalid cA/trailing fields, malformed-child offsets, shared
  limits, and redaction.
- **Edge** (`test/edge_test.dart`): 6 tests — exact message
  text, kind/error/value semantics, OID mismatch shapes,
  path-first validation ordering, and cA/path forms.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — cA round-trips, determinism,
  offset locality, and redaction.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame extensions and
  the model asserts only-[BasicConstraintsError] totality
  (framing and generic-extension failures surface unwrapped),
  determinism, and consistent values.
- **Differential**: 2 × 1,000 generated extensions (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes, cA flags, path-length bytes, offsets, and
  renderings (dep-lane extension failures compared by shape):
  zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
