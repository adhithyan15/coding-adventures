# coding_adventures_rsa_pss_hash_match (Dart)

Bounded RFC 8017 RSA-PSS hash-field matching: one exact
recomputed `H'` against one exact encoded `H` under a
caller-selected digest length and ceiling. The Dart lane of the
Rust `rsa-pss-hash-match` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_rsa_pss_hash_match/rsa_pss_hash_match.dart';

final policy = RsaPssHashMatchPolicy(32, 64);
final matched = validateRsaPssHashMatch(computed, encoded, policy);
print(matched.hashLength); // 32
```

## API

- [validateRsaPssHashMatch] — match `H'` against `H` (lengths
  first, then every byte; mismatch position never reported).
- [RsaPssHashMatchPolicy] — the validated digest length and
  ceiling.
- [ValidatedRsaPssHashMatch] — borrowed evidence of equality
  (redacted rendering).
- [RsaPssHashMatchPolicyError] ([ZeroHashLength],
  [ZeroMaximumHashBytes], [HashLengthExceedsMaximum]) /
  [RsaPssHashMatchError] ([ComputedHashLengthMismatch],
  [EncodedHashLengthMismatch], [HashMismatch]) — thrown on
  failure, mirroring the reference's `Result`s.

Porting notes: borrowed slices become `Uint8List` views (never
copies); the XOR-fold comparison consumes every byte exactly
like the reference. Negative policy lengths (unrepresentable
as `usize`) throw [ArgumentError]. Error renderings carry the
reference's `Display` text (Dart has a single rendering
channel; both reference renderings carry exactly the kind).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 8 reference
  tests — exact matching, data-driven lengths, policy bounds,
  check ordering, per-position mismatches, and redacted errors.
- **Edge** (`test/edge_test.dart`): 11 tests — exact message
  text, value semantics, policy ordering, borrowed evidence,
  single-byte/empty/all-zero corners.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — acceptance, mismatch detection,
  check ordering, and determinism.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes choose policies
  and hash pairs and the model asserts only-error totality,
  determinism, and oracle agreement.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
