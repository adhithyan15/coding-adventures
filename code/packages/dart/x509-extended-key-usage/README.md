# coding_adventures_x509_extended_key_usage (Dart)

Allocation-free RFC 5280 extended key usage decoding:
validates the 2.5.29.37 extension identifier, requires the
value to be one exact SEQUENCE of OIDs, and retains at most
64 purposes in wire order. The Dart lane of the Rust
`x509-extended-key-usage` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_extended_key_usage/x509_extended_key_usage.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';

final decoder = Asn1Decoder(Asn1Limits());
final root = decoder.decodeExact(Uint8List.fromList([
  0x30, 0x13, 0x06, 0x03, 0x55, 0x1d, 0x25,
  0x04, 0x0c, 0x30, 0x0a, 0x06, 0x08, 0x2b, 0x06, 0x01, 0x05, 0x05,
  0x07, 0x03, 0x01,
]));
final usage = decodeExtendedKeyUsage(
    decoder, decodeX509Extension(decoder, root));
print(usage.length); // 1
print(usage.contains([1, 3, 6, 1, 5, 5, 7, 3, 1])); // true
```

## API

- [decodeExtendedKeyUsage] — decode one generic extension as
  exact RFC 5280 Extended Key Usage (wrong extension id
  rejected before payload access; payload must be one exact
  SEQUENCE; empty lists, over-capacity lists, and invalid
  purpose identifiers rejected).
- [ExtendedKeyUsage] — one validated value with [length],
  [isEmpty], [get] (nullable, like the reference's `Option`),
  the wire-order [purposes] iterable, and [contains] over arc
  lists.
- [extendedKeyUsageOid] — the `2.5.29.37` arc list.
- [maxExtendedKeyPurposes] — the 64-purpose fixed capacity.
- [ExtendedKeyUsageError]
  ([ExtendedKeyUsageErrorKind]: [WrongExtensionId],
  [Structure], [Empty], [TooManyPurposes], [InvalidPurpose],
  plus the byte offset) — thrown on failure, mirroring the
  reference's `Result`.

Porting notes: the shared decoder threads through (limits and
element counts enforced across the outer framing, the inner
value, and every purpose OID). Structural failures keep their
kind and offset exactly like the reference, including the
framing/child offset split for malformed children and the
inner framing kind. Error renderings are byte-exact with the
reference's `Display`.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 11 reference
  tests — wire-order preservation, duplicates, exact capacity,
  over-capacity rejection, wrong-extension-id rejection,
  exact-SEQUENCE enforcement, invalid purposes, malformed-child
  offsets, shared limits, and redaction.
- **Edge** (`test/edge_test.dart`): 6 tests — exact message
  text, kind/error/value semantics, OID mismatch shapes, the
  65th-child capacity boundary, and below-framing element
  limits.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — purpose-list round-trips,
  determinism, offset locality, and redaction.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame extensions and
  the model asserts only-[ExtendedKeyUsageError] totality
  (framing and generic-extension failures surface unwrapped),
  determinism, and 1..64 acceptance.
- **Differential**: 2 × 1,000 generated extensions (two seeds,
  plus exact/over-capacity cases) against the Rust reference
  through twin drivers, comparing outcomes, purpose arcs,
  offsets, and renderings (dep-lane extension failures
  compared by shape): zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
