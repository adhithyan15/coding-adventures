# coding_adventures_rsa_pss_encoded_message_layout (Dart)

Bounded RSA-PSS encoded-message layout: validate the public
`maskedDB || H || 0xbc` outer shape under caller-selected hash
and salt lengths. The Dart lane of the Rust
`rsa-pss-encoded-message-layout` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart';

final policy = RsaPssEncodedMessageLayoutPolicy(32, 32, 66);
final layout = decodeRsaPssEncodedMessageLayout(
    Uint8List.fromList([...List<int>.filled(65, 0), 0xbc]), 528, policy);
print(layout.hash.length); // 32
print(layout.unusedHighBits); // 0
```

## API

- [decodeRsaPssEncodedMessageLayout] — validate one exact value
  (over-ceiling, zero-bits, length-mismatch, too-short,
  bad-trailer, and nonzero-high-bits inputs rejected, in that
  order).
- [RsaPssEncodedMessageLayoutPolicy] — the validated profile
  with [hashLength], [saltLength],
  [maximumEncodedMessageBytes], and [minimumEncodedMessageBytes].
- [ValidatedRsaPssEncodedMessageLayout] — the evidence with
  [encodedMessage], [maskedDataBlock], [hash],
  [encodedMessageBits], [saltLength], and [unusedHighBits].
- [RsaPssEncodedMessageLayoutError] ([EncodedMessageTooLongForPolicy],
  [ZeroEncodedMessageBits], [EncodedMessageLengthMismatch],
  [EncodedMessageTooShortForParameters], [InvalidTrailerField],
  [NonzeroUnusedHighBits]) and
  [RsaPssEncodedMessageLayoutPolicyError] ([ZeroHashLength],
  [ZeroMaximumEncodedMessageBytes], [LengthOverflow],
  [MaximumEncodedMessageTooSmall]) — thrown on failure,
  mirroring the reference's `Result`s.

Porting notes: the minimum width is computed exactly, so the
`u64` overflow verdict matches the reference's checked
arithmetic on every representable input; the `ceil(emBits/8)`
length divides first (adding before dividing would wrap a
top-value count). Error renderings are byte-exact with the
reference's `Display`s.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10 reference
  tests — exact borrows, driven boundaries, zero salt,
  policy bounds, zero/overflow/ceiling rejections,
  over-ceiling/short/trailer/high-bit rejections, and
  redacted errors.
- **Edge** (`test/edge_test.dart`): 6 tests — exact message
  text, policy/kind/error value semantics, policy boundaries
  (including the int64 ceiling), all eight unused-bit
  boundaries, negative/huge bit counts, and view borrows.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — layout round-trips,
  determinism, the decode model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame values and
  bit counts and the model asserts only-lane-error totality,
  determinism, and coherent values.
- **Differential**: 2 × 1,000 generated cases (two seeds,
  including int64-scale policies) against the Rust reference
  through twin drivers, comparing policies, outcomes,
  fields, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
