# coding_adventures_maxima_iir_compiler (Dart)

Maxima source to `IIRModule` lowering for the v0 subset — a direct
re-export of the macsyma lane's public API with no shim function.
The Dart lane of the Rust `maxima-iir-compiler` crate.

```dart
import 'package:coding_adventures_maxima_iir_compiler/maxima_iir_compiler.dart';

final module = compileSource('2 + 3\$\n', 'demo');
// Run it with coding_adventures_macsyma_vm's run(): there is no
// maxima-vm, since there is nothing Maxima-specific to run.
```

## API

Re-exported from `coding_adventures_macsyma_iir_compiler`:

- [compileSource]/[compile] — parse (or take) a worksheet and
  lower it into an `IIRModule`.
- [MacsymaIirError] — the failure type, unchanged (there is no
  Maxima-specific error shape).

Maxima and Macsyma share the exact same algebraic surface, so
the scope is identical to the macsyma lane's v0: worksheets,
integer arithmetic, assignment, and unevaluated symbolic
expressions.

## Validation

- **Unit** (`test/compile_test.dart`): mirrors all 5 reference
  tests end-to-end through `macsyma_vm`.
- **Edge** (`test/edge_test.dart`): 6 tests — entry-point and
  error-type identity, identical rejection texts and positions,
  threading, symbolic heads, and module shape.
- **Property** (`test/prop_test.dart`): 1 seeded property over
  the in-lane `pbt` package — the re-export matches the macsyma
  lane on every generated program (values, rejections, and
  emission shape).
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build source soup
  and the model asserts the re-export never diverges from the
  macsyma lane and stays total and deterministic.
- **Differential**: 2 × 1,000 generated worksheets (two seeds)
  against the Rust reference through twin drivers, comparing
  structural values and errors: zero mismatches.
- **Coverage**: vacuous by construction — a pure re-export has
  zero executable lines (the collector reports an empty file),
  so there is no coverage gate (see `BUILD`). The contract is
  verified by the identity/equivalence tests and the
  differential instead.
