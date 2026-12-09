# coding_adventures_tls13_signature_scheme_list (Dart)

Bounded TLS 1.3 signature-scheme list decoding: one exact
RFC 8446 section 4.2.3 length-prefixed vector of two-byte
`SignatureScheme` identifiers, the extension-data framing
shared by `signature_algorithms` and
`signature_algorithms_cert`. Unknown identifiers remain data
for a separate caller-owned policy. The Dart lane of the Rust
`tls13-signature-scheme-list` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_tls13_signature_scheme_list/tls13_signature_scheme_list.dart';

final list = decodeSignatureSchemeList(
    Uint8List.fromList([0, 4, 0x08, 0x04, 0x08, 0x05]),
    SignatureSchemeListLimits(8));
```

## API

- [decodeSignatureSchemeList] — decode one exact framing
  (count ceiling applied before any iterator exists).
- [SignatureSchemeList] — the borrowed value (`length`,
  `isEmpty`, `get`, `iter`, `contains`; identifiers never
  render).
- [SignatureSchemeIter] — the exact-size fused iterator with
  a `length` countdown.
- [SignatureSchemeListLimits] — the validated nonzero ceiling
  (at most [maxSignatureSchemeCount]).
- [SignatureSchemeListError] ([InvalidLimit],
  [MissingListLength], [EmptyList], [OddListLength],
  [ListLengthMismatch], [TooManySchemes]) — thrown on
  failure, mirroring the reference's `Result`.
- [signatureAlgorithmsExtensionType]/
  [signatureAlgorithmsCertExtensionType]/
  [maxSignatureSchemeCount] — protocol constants (13, 50,
  32767).

Porting notes: negative ceilings join the reference's invalid
channel (`0` and over-maximum share one error); negative or
overflowing `get` indices miss (`null`) like the reference's
checked arithmetic. Error renderings carry the reference's
`Display` text (Dart has a single rendering channel); the
value and iterator renderings mirror the reference's redacted
`Debug` shapes byte-exactly, including the non-exhaustive
marker.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 6 reference
  tests (ordered decode, exact-size fused iteration,
  malformed-vector rejection, limits/repeats, redaction,
  stable messages) and pins every error equality, the limits
  shape, and both `Debug` shapes byte-exactly.
- **Edge** (`test/edge_test.dart`): negative ceilings,
  ceiling boundaries (1/maximum), out-of-domain indices
  (negative, wrap-around, `2^63 - 1`), iterator `current`
  contract and independence, buffer borrowing, and framing
  extremes.
- **Property** (`test/prop_test.dart`): 4 seeded properties
  over the in-lane `pbt` package (framing round-trips,
  indexed-access agreement, exact ceiling binding, same-count
  rendering stability).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, accessor agreement, and exact-size fused
  iteration); 100% line coverage with all branches hit.
- **Differential**: twin Rust/Dart drivers over framing
  fixtures and seeded random corpora agree verdict-for-verdict
  (see the warehouse notes).
