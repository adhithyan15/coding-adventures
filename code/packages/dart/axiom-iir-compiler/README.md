# coding_adventures_axiom_iir_compiler (Dart)

Axiom CST to `IIRModule` lowering for the v0 subset: literal
integer arithmetic, assignment, and unevaluated symbolic
expressions. The Dart lane of the Rust `axiom-iir-compiler` crate.

```dart
import 'package:coding_adventures_axiom_iir_compiler/axiom_iir_compiler.dart';

final module = compileSource('2 + 3', 'demo');
// Run it with coding_adventures_axiom_vm's run().
```

## API

- [compileSource]/[compile] — parse (or take) a single Axiom
  expression and lower it into an `IIRModule`.
- [AxiomIirError] — the failure type (`message`, 1-based `line`
  and `column`).

`program` is a SINGLE expression (`axiom.grammar`'s own
`program = expr`), so there is no binding threading: a bare
`NAME` is always a free symbol, and `x := e` lowers `e` and
returns its value without binding anything. Division only takes
the evaluated path for exact literal-over-literal quotients;
anything symbolic becomes an inert `cons`-chain `Apply`.

Porting notes: the reference's `Result` throws instead; the
parser's `LexerError`/`GrammarParseError` fold into
`AxiomIirError("parse error: ...")` at 1:1. Checked `i64`
arithmetic is `BigInt`-based (Dart ints wrap silently); the
`~/` in the exact-division arm cannot throw (the remainder
check proves the divisor nonzero and the pair not MIN/-1).
The reference's single-child-`unary` passthrough arm is dead
(the unwrapper peels such nodes before dispatch) and the
emitted-IIR validation arm is unreachable (the emitter only
produces valid modules) — both are documented at the site,
and a corpus-wide validation test guards the invariant.

## Validation

- **Unit** (`test/compile_test.dart`): mirrors all 30 reference
  tests end-to-end through `axiom_vm`.
- **Oracle** (`test/oracle_test.dart`): all 19 corpus entries
  through compile → run → read-back → `printAxiom`, plus 9
  pins for the ported printer. (The reference also
  re-validates each literal against a live `axiom-runtime`
  session; that half tests another crate and is documented in
  the file.)
- **Edge** (`test/edge_test.dart`): 25 tests — concrete
  `sub`/`mul`, literal-degradation paths, bignum and parse
  errors, error text and equality, corpus-wide validation,
  register counts, first-node passthrough, and hand-built
  trees for every shape the grammar never emits.
- **Property** (`test/prop_test.dart`): 3 seeded properties over
  the in-lane `pbt` package — evaluation determinism,
  emission validity, and literal round-trips at the box
  boundary.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build source soup
  and the model asserts totality and determinism.
- **Differential**: 2 × 1,000 generated sources (two seeds)
  against the Rust reference through twin drivers, comparing
  structural values and errors: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
