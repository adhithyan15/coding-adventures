# coding_adventures_tls13_supported_groups (Dart)

Bounded TLS 1.3 `supported_groups` extension-data decoding: one
exact RFC 8446 section 4.2.7 length-prefixed vector of two-byte
`NamedGroup` identifiers. Unknown identifiers remain data for a
separate caller-owned policy. The Dart lane of the Rust
`tls13-supported-groups` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_tls13_supported_groups/tls13_supported_groups.dart';

final list = decodeSupportedGroups(
    Uint8List.fromList([0, 4, 0x00, 0x1d, 0x00, 0x17]),
    NamedGroupListLimits(8));
```

## API

- [decodeSupportedGroups] — decode one exact framing (count
  ceiling applied before any iterator exists).
- [NamedGroupList] — the borrowed value (`length`, `isEmpty`,
  `get`, `iter`, `contains`; identifiers never render).
- [NamedGroupIter] — the exact-size fused iterator with a
  `length` countdown.
- [NamedGroupListLimits] — the validated nonzero ceiling (at
  most [maxNamedGroupCount]).
- [NamedGroupListError] ([InvalidLimit], [MissingListLength],
  [EmptyList], [OddListLength], [ListLengthMismatch],
  [TooManyGroups]) — thrown on failure, mirroring the
  reference's `Result`.
- [supportedGroupsExtensionType]/[maxNamedGroupCount] —
  protocol constants (10, 32767).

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
  tests (ordered decode, exact-size fused redacted iteration,
  malformed-vector rejection, limits/repeats, list redaction,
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
