# coding_adventures_rsa_pss_data_block (Dart)

Bounded RSA-PSS data-block validation: `PS || 0x01 || salt`
structure under a caller-owned bound. The Dart lane of the
Rust `rsa-pss-data-block` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_rsa_pss_data_block/rsa_pss_data_block.dart';

final policy = RsaPssDataBlockPolicy(2, 8);
final validated = validateRsaPssDataBlock(
    Uint8List.fromList([0, 0, 0, 0, 0, 1, 0xaa, 0xbb]), policy);
print(validated.paddingStringLength); // 5
print(validated.salt); // [170, 187]
```

## API

- [validateRsaPssDataBlock] — validate one exact unmasked
  block, borrowing the salt (over-ceiling, under-length,
  nonzero-padding, and bad-delimiter inputs rejected, in that
  order).
- [RsaPssDataBlockPolicy] — the validated salt length with
  [maximumDataBlockBytes] and [minimumDataBlockBytes]; a zero
  ceiling throws [ZeroMaximumDataBlockBytes], an unusable one
  throws [MaximumDataBlockTooSmall], and negative inputs
  (unrepresentable as the reference `usize`) fail closed.
- [ValidatedRsaPssDataBlock] — the evidence with [dataBlock],
  [salt], and [paddingStringLength].
- [RsaPssDataBlockError] ([DataBlockTooLongForPolicy],
  [DataBlockTooShortForSalt], [NonzeroPaddingString],
  [InvalidDelimiter]) and [RsaPssDataBlockPolicyError]
  ([ZeroMaximumDataBlockBytes], [LengthOverflow],
  [MaximumDataBlockTooSmall]) — thrown on failure, mirroring
  the reference's `Result`s.

Porting notes: the minimum-width check is spelled without the
addition (`salt >= maximum`), which is exactly the
reference's `maximum < salt + 1` over non-negative values and
needs no overflow arm; [LengthOverflow] needs
`salt == u64::MAX`, which Dart's `int` cannot express, so the
variant survives as a type with exact rendering tests. Error
renderings are byte-exact with the reference's `Display`s.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10 reference
  tests — exact borrows, zero padding, zero salt, public
  bounds, policy rejections, over-ceiling/short/nonzero/
  delimiter rejections, and redacted errors.
- **Edge** (`test/edge_test.dart`): 4 tests — exact message
  text, policy/kind/error value semantics, policy boundaries
  (including the int64 ceiling), and view borrows.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — block round-trips,
  determinism, the validation model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame blocks and
  policies and the model asserts only-lane-error totality,
  determinism, and canonical values.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the Rust reference through twin drivers, comparing
  policies, outcomes, paddings, salts, and renderings: zero
  mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
