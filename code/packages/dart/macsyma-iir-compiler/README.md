# coding_adventures_macsyma_iir_compiler (Dart)

Macsyma CST to `IIRModule` lowering for the v0 subset: worksheets,
integer arithmetic, assignment, and unevaluated symbolic
expressions. The Dart lane of the Rust `macsyma-iir-compiler` crate.

```dart
import 'package:coding_adventures_macsyma_iir_compiler/macsyma_iir_compiler.dart';

final module = compileSource('2 + 3\$\n', 'demo');
// Run it with coding_adventures_macsyma_vm's run().
```

## API

- [compileSource]/[compile] — parse (or take) a Macsyma worksheet
  and lower it into an `IIRModule`.
- [MacsymaIirError] — the failure type (`message`, 1-based `line`
  and `column`).

`program` is a multi-statement worksheet: each statement sees the
assignments of every statement before it (`env` threading), the
module returns the LAST statement's value, and an empty program
evaluates to nil. Division only takes the evaluated path for exact
literal-over-literal quotients; anything symbolic becomes an inert
`cons`-chain `Apply`.

Porting notes: the reference's `Result` throws instead. Parse
failures fold into `MacsymaIirError("parse error: ...")` with the
failing token's position, exactly like the reference's own
mapping; lexer failures (which the reference lets panic — a
crash, not a contract) map to the same clean shape. Checked `i64`
arithmetic is `BigInt`-based (Dart ints wrap silently); the `~/`
in the exact-division arm cannot throw (the remainder check
proves the divisor nonzero and the pair not MIN/-1). The
reference's single-child-`unary` passthrough arm is dead (the
unwrapper peels such nodes before dispatch) and the emitted-IIR
validation arm is unreachable (the emitter only produces valid
modules) — both are documented at the site, and a corpus-wide
validation test guards the invariant.

## Validation

- **Unit** (`test/compile_test.dart`): mirrors all 31 reference
  tests end-to-end through `macsyma_vm`.
- **Oracle** (`test/oracle_test.dart`): all 21 corpus entries
  through compile → run → read-back → `prettyMacsyma`. (The
  reference also re-validates each literal against a live
  `macsyma-runtime` session; that half tests another crate and is
  documented in the file.)
- **Edge** (`test/edge_test.dart`): 71 tests — exact rejection
  strings, guard boundaries, error positions, module shape,
  division-exactness messages, hand-built trees for every shape
  the grammar never emits, and 9 renderer pins.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — evaluation determinism, emission
  validity, literal round-trips at the box boundary, and
  worksheet threading against a `BigInt` model.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build source soup
  and the model asserts totality and determinism.
- **Differential**: 2 × 1,000 generated worksheets (two seeds)
  against the Rust reference through twin drivers, comparing
  structural values and errors: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
