# coding_adventures_rsa_pss_data_block_unmask (Dart)

Bounded RFC 8017 RSA-PSS data-block unmasking: `maskedDB XOR
mask` in caller-owned memory, then the `emBits` high-bit clear.
The Dart lane of the Rust `rsa-pss-data-block-unmask` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_rsa_pss_data_block_unmask/rsa_pss_data_block_unmask.dart';

final output = Uint8List(4);
final unmasked = unmaskRsaPssDataBlock(
    masked, mask, output, 1, RsaPssDataBlockUnmaskPolicy(4));
print(unmasked.dataBlock);
```

## API

- [unmaskRsaPssDataBlock] — XOR the mask, clear the high bits
  (every length and the bit count validated first; failures
  leave the output untouched).
- [RsaPssDataBlockUnmaskPolicy] — the validated byte ceiling.
- [UnmaskedRsaPssDataBlock] — borrowed evidence of the result
  (redacted rendering).
- [RsaPssDataBlockUnmaskPolicyError]
  ([ZeroMaximumDataBlockBytes]) / [RsaPssDataBlockUnmaskError]
  ([EmptyMaskedDataBlock], [MaskedDataBlockTooLongForPolicy],
  [DataBlockMaskLengthMismatch], [OutputLengthMismatch],
  [InvalidUnusedHighBits]) — thrown on failure, mirroring the
  reference's `Result`s.

Porting notes: borrowed slices become `Uint8List` views (never
copies). A negative bit count is outside RFC 8017's zero-to-
seven range and reports [InvalidUnusedHighBits], exactly like
an oversized count; a negative ceiling (unrepresentable as
`usize`) throws [ArgumentError]. Error renderings carry the
reference's `Display` text (Dart has a single rendering
channel; both reference renderings carry exactly the kind).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 9 reference
  tests — the worked vector, every bit count, ceiling
  enforcement, all five rejections, and redacted errors.
- **Edge** (`test/edge_test.dart`): 12 tests — exact message
  text, value semantics, check ordering, output aliasing,
  negative-input adaptations, and bit-clear corners.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — XOR correctness, failure
  atomicity, empty-first ordering, and determinism.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes choose every
  operand and the model asserts only-error totality,
  determinism, atomicity, and exact XORs.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the Rust reference through twin drivers, comparing
  outputs, outcomes, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
