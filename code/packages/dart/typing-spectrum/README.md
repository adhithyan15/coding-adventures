# coding_adventures_typing_spectrum (Dart)

Compilation strategy for the optional-typing spectrum: [advise]
maps a checked module to compilation modes and JIT thresholds.
The Dart lane of the Rust `typing-spectrum` crate (LANG22).

```dart
import 'package:coding_adventures_typing_spectrum/typing_spectrum.dart';

final advisory = advise(module);
print(advisory.summary());
```

## API

- [CompilationMode] — the five pipeline modes with
  [CompilationMode.recommendedFor] (70% partial cutoff),
  descriptions, deopt/profile queries, speedup ranges, and
  short-name displays.
- [JitPromotionThreshold] — call-count thresholds per tier
  (0/10–100/100) with partial interpolation, `shouldPromote`,
  and labels.
- Canonical types (`canonical.dart`) — the universal IIR type
  vocabulary plus [mapFrontendType] per-language lowering.
- [FunctionAdvisory]/[CompilationAdvisory] — per-function and
  module strategies with exact summary formats.
- [advise] — the entry point: per-function tiers from
  `FunctionTypeStatus`, averaged module tier, recommended
  mode, warning count.

Fractions are `double` (the reference uses `f32`); float
boundaries that depend on `f32` rounding (threshold
interpolation, the 70% cutoff) emulate `f32` inputs, verified
bit-for-bit against the reference over a 302-case sweep.

## Validation

- **Unit** (`test/threshold_test.dart`,
  `test/mode_test.dart`, `test/canonical_test.dart`,
  `test/advisory_test.dart`): mirrors all 59 reference tests.
- **Edge** (`test/edge_test.dart`): 17 tests — NaN thresholds,
  labels, equality, all descriptions and displays, the f32
  boundary, the full mapping table, partially-typed
  interpolation, empty modules, untyped filters, exact
  summaries, astral-name padding, and percent formats.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — threshold determinism and
  monotonicity, mode laws, canonical mapping laws, and
  advisory determinism and shape.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes drive tiers,
  mappings, and modules and the model asserts totality,
  determinism, and agreement.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the compiled Rust reference through twin drivers,
  comparing advisories, tier sweeps, and mappings (fractions
  within 1e-6, all else byte-exact): zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
