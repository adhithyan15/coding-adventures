# coding_adventures_cas_pretty_printer (Dart)

Pretty-printer for `symbolic_ir` expressions in multiple CAS
dialects (Macsyma, Maple, Mathematica, Lisp) plus 2D box layout.
The Dart lane of the Rust `cas-pretty-printer` crate.

```dart
import 'package:coding_adventures_cas_pretty_printer/cas_pretty_printer.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;

final expr = sir.apply(sir.sym('Add'), [sir.sym('x'), sir.intNode(1)]);
print(pretty(expr, const MacsymaDialect())); // x + 1
print(pretty(expr, const MathematicaDialect())); // x + 1
print(formatLisp(expr)); // (Add x 1)
```

## API

- [pretty]/[pretty2d] — render a node linearly or as a 2D box
  string in a dialect.
- [MacsymaDialect]/[MapleDialect]/[MathematicaDialect]/[LispDialect]
  — the four dialects; [Dialect] is the interface for custom ones.
- [formatLisp] — an isolated always-prefix renderer that bypasses
  the walker (no sugar, no registered formatters).
- [registerHeadFormatter]/[unregisterHeadFormatter] — a
  process-global registry for custom head renderers.
- [LayoutBox]/[Align]/[atom]/[hbox]/[vbox] — the 2D box algebra.
- `defaultBinaryOp`/`defaultUnaryOp`/`defaultFunctionName`/
  `defaultPrecedence` and the `prec*` constants — the shared
  tables custom dialects delegate to.

Porting notes: the reference's `Result`-free design ports
directly (rendering cannot fail). The head-formatter registry
needs no mutex (Dart is single-threaded per isolate). Box
widths count Unicode scalar values (`runes`), matching Rust's
`chars().count()`. Floats render with Dart's own shortest
spelling, which agrees with Rust's `{:?}` on ordinary values
(`3.14`, `2.5`) — the only values the reference tests pin;
extreme exponents are a documented boundary (Dart spells
`1e+21` where Rust spells `1e21`).

## Validation

- **Unit** (`test/printer_test.dart`): mirrors all 78 reference
  tests across every dialect, the registry, and box layout.
- **Edge** (`test/edge_test.dart`): 32 tests — table sweeps,
  dialect corners, float pins, box geometry, and value
  semantics.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — rendering determinism,
  linearity with balanced brackets, 2D rectangularity, and
  bare leaves.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build IR tree soup
  and the model asserts totality, determinism, balance, and
  rectangularity.
- **Differential**: 2 × 1,000 generated trees (two seeds)
  against the Rust reference through twin drivers, comparing
  every dialect, 2D layout, and Lisp output: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
