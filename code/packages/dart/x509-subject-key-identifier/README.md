# coding_adventures_x509_subject_key_identifier (Dart)

Allocation-free RFC 5280 subject key identifier decoding:
validates the 2.5.29.14 extension identifier, requires the
value to be one exact non-empty OCTET STRING under a
caller-owned byte ceiling. The Dart lane of the Rust
`x509-subject-key-identifier` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_subject_key_identifier/x509_subject_key_identifier.dart';

final decoder = Asn1Decoder(Asn1Limits());
final root = decoder.decodeExact(Uint8List.fromList([
  0x30, 0x0d, 0x06, 0x03, 0x55, 0x1d, 0x0e,
  0x04, 0x06, 0x04, 0x04, 0xde, 0xad, 0xbe, 0xef,
]));
final ski = decodeSubjectKeyIdentifier(decoder,
    decodeX509Extension(decoder, root), SubjectKeyIdentifierPolicy(64));
print(ski.identifier); // [222, 173, 190, 239]
```

## API

- [decodeSubjectKeyIdentifier] — decode one generic extension
  as exact RFC 5280 Subject Key Identifier (wrong extension id
  rejected before payload access; payload must be one exact
  primitive OCTET STRING; empty and over-ceiling identifiers
  rejected).
- [SubjectKeyIdentifier] — one validated value with the exact
  non-empty [identifier] octets (a defensive copy).
- [SubjectKeyIdentifierPolicy] — the validated nonzero
  caller-owned ceiling ([maximumIdentifierBytes]); zero (and
  the negative values unrepresentable as the reference `usize`)
  throws [SubjectKeyIdentifierPolicyError].
- [subjectKeyIdentifierOid] — the `2.5.29.14` arc list.
- [SubjectKeyIdentifierError]
  ([SubjectKeyIdentifierErrorKind]: [WrongExtensionId],
  [Structure], [InvalidIdentifier], [EmptyIdentifier],
  [IdentifierTooLong], plus the byte offset) — thrown on
  failure, mirroring the reference's `Result`.

Porting notes: the shared decoder threads through (limits and
element counts enforced across the outer framing and the inner
value). Structural and identifier failures keep their kind and
offset exactly like the reference, including the inner framing
kind. Error renderings are byte-exact with the reference's
`Display`, for both the decode and the policy errors.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 6 reference
  tests — exact borrowed decoding, outer criticality,
  wrong-OID rejection, exact-OCTET-STRING enforcement, empty /
  over-policy rejections, and policy validation with
  redaction.
- **Edge** (`test/edge_test.dart`): 7 tests — exact message
  text, kind/error/policy value semantics, identifier value
  semantics with defensive copies, policy boundaries, OID
  mismatch shapes, long-form header offsets, and constructed
  OCTET STRING rejection.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — identifier round-trips under
  fitting ceilings, determinism, offset locality, and
  redaction.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame extensions and
  the model asserts only-[SubjectKeyIdentifierError] totality
  (framing, generic-extension, and policy failures surface
  unwrapped), determinism, and 1..64 acceptance.
- **Differential**: 2 × 1,000 generated extensions (two seeds)
  against the Rust reference through twin drivers at a fixed
  64-byte ceiling, comparing outcomes, identifier bytes,
  offsets, and renderings (dep-lane extension failures
  compared by shape): zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
