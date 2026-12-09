# coding_adventures_rsa_pss_message_prime (Dart)

Bounded RSA-PSS `M'` construction: exact `0x00*8 || mHash ||
salt` bytes in caller-provided output under caller-selected
length policy. The Dart lane of the Rust
`rsa-pss-message-prime` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_rsa_pss_message_prime/rsa_pss_message_prime.dart';

final policy = RsaPssMessagePrimePolicy(32, 32, 72);
final output = Uint8List(72);
final encoded = encodeRsaPssMessagePrime(
    Uint8List(32), Uint8List(32), output, policy);
print(encoded.bytes.sublist(0, 8)); // [0, 0, 0, 0, 0, 0, 0, 0]
```

## API

- [encodeRsaPssMessagePrime] — construct the exact bytes
  (input/output lengths checked before any mutation).
- [RsaPssMessagePrimePolicy] — the validated profile with
  [messageHashLength], [saltLength],
  [maximumMessagePrimeBytes], and [messagePrimeLength]; zero
  hashes/ceilings throw their kinds, an unusable ceiling throws
  [MaximumMessagePrimeTooSmall], and negative inputs
  (unrepresentable as the reference `usize`) fail closed.
- [EncodedRsaPssMessagePrime] — the evidence with [bytes],
  [messageHash], and [salt] views into the output.
- [RsaPssMessagePrimeError] ([MessageHashLengthMismatch],
  [SaltLengthMismatch], [OutputLengthMismatch]) and
  [RsaPssMessagePrimePolicyError] ([ZeroMessageHashLength],
  [ZeroMaximumMessagePrimeBytes], [LengthOverflow],
  [MaximumMessagePrimeTooSmall]) — thrown on failure,
  mirroring the reference's `Result`s.

Porting notes: the canonical total is computed exactly, so the
`u64` overflow verdict matches the reference's checked
arithmetic on every representable input (verified
differentially at int64 scale). Error renderings are
byte-exact with the reference's `Display`s.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10 reference
  tests — exact borrows, zero salt, driven profiles, public
  bounds, zero/ceiling rejections, overflow mapping,
  length-mismatch ordering with atomic outputs, and redacted
  errors.
- **Edge** (`test/edge_test.dart`): 5 tests — exact message
  text, policy/kind/error value semantics, policy boundaries
  (including the int64 ceiling), check ordering, and view
  directions.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — profile round-trips,
  determinism, the construction model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame profiles
  and inputs and the model asserts only-lane-error totality,
  determinism, and exact layouts.
- **Differential**: 2 × 1,000 generated cases (two seeds,
  including int64-scale policies) against the Rust reference
  through twin drivers, comparing policies, outcomes, bytes,
  and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
