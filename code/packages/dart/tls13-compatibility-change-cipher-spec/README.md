# coding_adventures_tls13_compatibility_change_cipher_spec (Dart)

Exact TLS 1.3 compatibility ChangeCipherSpec body framing: the
single canonical `0x01` octet, decoded and encoded without
allocation. The Dart lane of the Rust
`tls13-compatibility-change-cipher-spec` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_tls13_compatibility_change_cipher_spec/tls13_compatibility_change_cipher_spec.dart';

final message =
    decodeCompatibilityChangeCipherSpec(Uint8List.fromList([1]));
final output = Uint8List.fromList([0xa5, 0xa5]);
final used = encodeCompatibilityChangeCipherSpec(message, output);
print(used); // 1
print(output); // [1, 165]
```

## API

- [decodeCompatibilityChangeCipherSpec] — decode one exact
  body (anything but the single `0x01` octet fails).
- [encodeCompatibilityChangeCipherSpec] — encode the canonical
  body, returning the byte count; empty outputs fail with
  [OutputTooSmall] before any write.
- [CompatibilityChangeCipherSpec] — the unforgeable evidence
  value with [wireValue].
- [CompatibilityChangeCipherSpecError]
  ([CompatibilityChangeCipherSpecErrorKind]: [InvalidBodyLength],
  [InvalidBody], [OutputTooSmall]) — thrown on failure,
  mirroring the reference's `Result`.

Porting notes: error renderings are byte-exact with the
reference's `Display`, and the value rendering mirrors its
bare `Debug` form.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 6 reference
  tests — the canonical body, exact-length enforcement, the
  exhaustive noncanonical sweep, atomic encoding, empty
  outputs, and stable redacted errors.
- **Edge** (`test/edge_test.dart`): 4 tests — exact message
  text, kind/error/value semantics, the reference doctest,
  and exact-fit encoding.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — the one-byte decision model,
  determinism, encode atomicity, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame bodies and
  the model asserts
  only-[CompatibilityChangeCipherSpecError] totality,
  determinism, and exact re-encoding.
- **Differential**: the exhaustive single-octet sweep plus 2 ×
  1,000 generated bodies (two seeds) against the Rust
  reference through twin drivers, comparing outcomes, bytes,
  buffer states, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
