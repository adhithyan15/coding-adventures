# coding_adventures_iir_type_checker (Dart)

Optional-typing spectrum checker for InterpreterIR: [TypingTier]
classification, [checkModule] annotation validation,
[inferTypesMut] SSA-propagation inference, and the combined
[inferAndCheck] pipeline. The Dart lane of the Rust
`iir-type-checker` crate.

```dart
import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;

final module = iir.IIRModule(name: 'demo', language: 'tetrad');
final report = inferAndCheck(module);
print(report.summary()); // tier=Untyped typed=0% errors=0 ...
```

## API

- [TypingTier] — `Untyped` / `Partial(fraction)` / `FullyTyped`
  with [TypingTier.fromFraction] (two-decimal rounding),
  `isFullyTyped`/`isUntyped`, `typedFraction`, and exact
  percent displays.
- [ErrorKind] — `InvalidType`/`TypeMismatch`/`ConditionNotBool`
  with severity ordering (`Comparable` plus relational
  operators, mirroring the reference's derived `Ord`).
- [TypeCheckError]/[TypeCheckWarning] — diagnostics with exact
  `[kind] fn:idx — message` displays.
- [TypeCheckReport] — tier, fraction, errors, warnings, and the
  inferred-types map, with `ok()` and the exact `summary()`
  format.
- [checkModule] — read-only validation: typed-fraction
  counting, `InvalidType` hints, binary-op `TypeMismatch`,
  branch `ConditionNotBool`.
- [measureTier] — fraction without errors (kept `pub(crate)` in
  the reference for future internal use; public here because
  Dart has no crate-privacy).
- [inferTypesMut] — fixed-point SSA inference (rules R1–R8),
  mutating `"any"` hints in place and returning the new
  annotations.
- [inferAndCheck] — inference followed by checking, attaching
  the inferred map to the report.

Fractions are `double` (the reference uses `f32`); rounding and
whole-percent displays match the reference exactly, including
ties-to-even (Rust `{:.0}` semantics).

## Validation

- **Unit** (`test/tier_test.dart`, `test/errors_test.dart`,
  `test/report_test.dart`, `test/check_test.dart`,
  `test/infer_test.dart`, `test/type_checker_test.dart`):
  mirrors all 43 reference tests.
- **Edge** (`test/edge_test.dart`): 34 tests — percent ties,
  specials, huge, and negatives, ordering operators,
  equality/hash codes, exact displays, dest-less and
  void-hinted instructions, silent branches and short-src
  binary ops, every inference rule arm, cross-function
  last-write, and `measureTier` agreement.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — determinism/totality, inference
  attachment and idempotence, measure agreement, tier/summary
  consistency, and inference monotonicity.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes decode into
  modules and the model asserts totality, determinism,
  agreement, and monotonicity.
- **Differential**: 2 × 1,000 generated modules (two seeds)
  against the compiled Rust reference through twin drivers,
  comparing tiers, counts, errors, summaries, inferred maps,
  and post-inference hints: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions (the only `FN` record without hit data is the
  implicit `ErrorKind` constructor, which runs only as
  compile-time const evaluation).
