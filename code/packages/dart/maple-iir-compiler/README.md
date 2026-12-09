# coding_adventures_maple_iir_compiler (Dart)

Maple CST to `IIRModule` lowering for the v0 subset: worksheets,
integer arithmetic, assignment, and unevaluated symbolic
expressions. The Dart lane of the Rust `maple-iir-compiler` crate.

```dart
import 'package:coding_adventures_maple_iir_compiler/maple_iir_compiler.dart';

final module = compileSource('2 + 3;\n', 'demo');
// Run it with coding_adventures_maple_vm's run().
```

## API

- [compileSource]/[compile] — parse (or take) a Maple worksheet
  and lower it into an `IIRModule`.
- [MapleIirError] — the failure type (`message`, 1-based `line`
  and `column`).

`program` is a multi-line worksheet of `;`-terminated
`statement_line`s (blank lines skipped) plus an optional final
bare `statement`: each statement sees the assignments of every
statement before it (`env` threading), the module returns the
LAST statement's value, and an empty program evaluates to nil.
Assignment is `x := expr` (the LHS is always a bare `NAME` by
grammar construction; an `arrow_def` RHS is rejected as an
arrow function definition). Division only takes the evaluated
path for exact literal-over-literal quotients; anything symbolic
becomes an inert `cons`-chain `Apply`. Maple's grammar has no
unary plus and no `STRING` token, but `true`/`false` ARE
boolean-literal keywords (rejected outright) — and it spells
multiplication `TIMES`. Both `;` and `:` terminate statements.

Porting notes: the reference's `Result` throws instead. Parse
failures fold into `MapleIirError("parse error: ...")` at 1:1,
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
  tests end-to-end through `maple_vm`.
- **Oracle** (`test/oracle_test.dart`): all 20 corpus entries
  through compile → run → read-back → `printMaple`. (The
  reference also re-validates each literal against a live
  `maple-runtime` session; that half tests another crate and is
  documented in the file.)
- **Edge** (`test/edge_test.dart`): 91 tests — exact rejection
  strings, guard boundaries, error positions, module shape,
  division-exactness messages, hand-built trees for every shape
  the grammar never emits, and 21 renderer pins.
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
