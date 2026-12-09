# coding_adventures_mccarthy_lisp_iir_compiler (Dart)

McCarthy 1960 Lisp → `IIRModule` lowering: walks the generic CST
from `parseMcCarthyToCst` (never the typed AST — LANG84) and
lowers McCarthy programs into an `IIRModule` for
`mccarthy-lisp-vm`. The Dart lane of the Rust
`mccarthy-lisp-iir-compiler` crate.

```dart
import 'package:coding_adventures_mccarthy_lisp_iir_compiler/mccarthy_lisp_iir_compiler.dart';

final module = compileSource("(CAR '(A B C))", 'demo');
// Run it with coding_adventures_mccarthy_lisp_vm's run().
```

## API

- [compileSource]/[compileAst] — parse (or take) a McCarthy
  program and lower it into an `IIRModule`.
- [CompileError] — the failure type (a message; parse failures
  carry the `parse: ` prefix).

A program is a sequence of top-level S-expressions lowered into
a single `main` function returning the last form's value (an
empty program returns nil). Supported forms: integer/symbol/nil
literals, `QUOTE` (spelled out or `'`), `CONS`/`CAR`/`CDR`,
`ATOM`/`EQ` (derived), `COND` (jump chains), direct and valued
`LAMBDA` (with precise free-variable capture as leading
parameters), and `LABEL` (recursion + recursive closures),
plus dynamic `apply` for parameter-held or computed heads. A
bare symbol resolves only to an enclosing parameter; anything
else unbound is an error rather than a silent mis-lowering.

Porting notes: the reference's `Result` throws instead. Parse
failures fold into `CompileError("parse: ...")`, matching the
reference's own mapping. The `Sx`/`Shape`/`Cell` CST cursors are
sealed classes; capture sets are sorted (`SplayTreeSet`) so
emission is deterministic. Four provably-dead defensive arms
from the reference (single-child-unwrap and post-check
classification fallbacks, the empty-application check, and the
`Symbol` kind arm) are removed with proof comments instead of
coveraged out, since every lowered tree has passed the
validation pass; the emitted-IIR validation check is likewise
dropped with a corpus-wide validation test guarding the
invariant.

## Validation

- **Unit** (`test/compile_test.dart`): mirrors all 42 reference
  tests (IIR-shape assertions).
- **CST walk** (`test/cst_walk_test.dart`): mirrors all 21
  reference `cst_walk` tests — the no-typed-AST source check,
  the `compileAst` entry point, and CST edge cases end to end.
- **E2E** (`test/e2e_test.dart`): mirrors all 52 reference
  `run_e2e` tests through `mccarthy-lisp-vm`.
- **Edge** (`test/edge_test.dart`): 25 tests — hand-built trees
  for the validation arms, malformed-form messages, capture
  corners, and DoS boundaries.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — compilation and evaluation
  determinism, emission validity, and quoted-data round-trips.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build source soup
  and the model asserts totality and determinism under a small
  execution budget.
- **Differential**: 2 × 1,000 generated programs (two seeds)
  against the Rust reference through twin drivers, comparing
  structural values and errors: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
