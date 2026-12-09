# coding_adventures_rsa_pss_mgf1_sha512 (Dart)

Bounded RFC 8017 MGF1 expansion for SHA-512 RSA-PSS
verification: `SHA-512(seed || I2OSP(counter, 4))` blocks under a
caller-selected work ceiling. The Dart lane of the Rust
`rsa-pss-mgf1-sha512` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_rsa_pss_mgf1_sha512/rsa_pss_mgf1_sha512.dart';

final seed = Uint8List.fromList([for (var i = 0; i < 64; i++) i]);
final output = Uint8List(191);
generateMgf1Sha512Mask(seed, output, Mgf1Sha512Limits(191));
```

## API

- [generateMgf1Sha512Mask] — expand a 64-byte seed into
  caller-owned output (empty output valid, policy failures
  atomic).
- [Mgf1Sha512Limits] — the validated nonzero ceiling (at most
  [maximumMgf1MaskLength]).
- [Mgf1Sha512LimitsError] ([ZeroMaximumMaskBytes],
  [MaximumMaskTooLong]) / [Mgf1Sha512Error]
  ([MaskTooLongForPolicy]) — thrown on failure, mirroring the
  reference's `Result`s.
- [sha512DigestLength]/[mgf1CounterLength]/
  [maximumMgf1MaskLength] — framing constants (64, 4,
  274877906944).

Porting notes: the `[u8; 64]` seed becomes a length-checked
`Uint8List`; negative ceilings (unrepresentable as `usize`)
throw [ArgumentError]. Error renderings carry the reference's
`Display` text (Dart has a single rendering channel; both
reference renderings carry exactly the kind).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 8 reference
  tests — the 191-byte RFC vector, prefix consistency, empty
  output, atomicity, ceiling validation (incl. the 64-bit-only
  case, unconditional here), constants, and redacted errors.
- **Edge** (`test/edge_test.dart`): 11 tests — value semantics,
  ceiling bounds, seed validation, exact-ceiling output, block
  boundaries, seed sensitivity, a second pinned vector, and
  atomicity at any overrun.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — prefix consistency,
  determinism, policy atomicity, and ceiling enforcement.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes choose seeds,
  lengths, and ceilings and the model asserts only-error
  totality, determinism, prefix consistency, and atomicity.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the Rust reference through twin drivers, comparing
  masks, outcomes, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
