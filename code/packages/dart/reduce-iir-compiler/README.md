# coding_adventures_reduce_iir_compiler (Dart)

Reduce CST to `IIRModule` lowering for the v0 subset: worksheets,
integer arithmetic, assignment, and unevaluated symbolic
expressions. The Dart lane of the Rust `reduce-iir-compiler` crate.

```dart
import 'package:coding_adventures_reduce_iir_compiler/reduce_iir_compiler.dart';

final module = compileSource('2 + 3;\n', 'demo');
// Run it with coding_adventures_reduce_vm's run().
```

## API

- [compileSource]/[compile] — parse (or take) a Reduce worksheet
  and lower it into an `IIRModule`.
- [ReduceIirError] — the failure type (`message`, 1-based `line`
  and `column`).

`program` is a multi-line worksheet of `;`-terminated
`statement_line`s (blank lines skipped) plus an optional final
bare `statement`: each statement sees the assignments of every
statement before it (`env` threading), the module returns the
LAST statement's value, and an empty program evaluates to nil.
Assignment is `x := expr` (one `ASSIGN` token; a non-name LHS is
rejected as a procedure definition before it can fall through to
the call rejection). Division only takes the evaluated path for
exact literal-over-literal quotients; anything symbolic becomes
an inert `cons`-chain `Apply`. Reduce's grammar has no unary
plus, no `STRING` token, and no boolean keywords — and spells
multiplication `TIMES`.

Porting notes: the reference's `Result` throws instead. Parse
failures fold into `ReduceIirError("parse error: ...")` at 1:1,
exactly like the reference's own mapping. Checked `i64`
arithmetic is `BigInt`-based (Dart ints wrap silently); the `~/`
in the exact-division arm cannot throw (the remainder check
proves the divisor nonzero and the pair not MIN/-1). The
reference's single-child-`unary` passthrough arm is dead (the
unwrapper peels such nodes before dispatch) and the emitted-IIR
validation arm is unreachable (the emitter only produces valid
modules) — both are documented at the site, and a corpus-wide
validation test guards the invariant.

## Validation

- **Unit** (`test/compile_test.dart`): mirrors all 32 reference
  tests end-to-end through `reduce_vm`.
- **Oracle** (`test/oracle_test.dart`): all 20 corpus entries
  through compile → run → read-back → `printReduce`. (The
  reference also re-validates each literal against a live
  `reduce-runtime` session; that half tests another crate and is
  documented in the file.)
- **Edge** (`test/edge_test.dart`): 83 tests — exact rejection
  strings, guard boundaries, error positions, module shape,
  division-exactness messages, hand-built trees for every shape
  the grammar never emits, and 17 renderer pins.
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
