# coding_adventures_constraint_instructions (Dart)

The Constraint-VM IR: instruction opcodes, validated programs, and
a round-trip-exact text serialiser/parser. The Dart lane of the
Rust `constraint-instructions` crate.

```dart
import 'package:coding_adventures_constraint_core/constraint_core.dart'
    as core;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart';

final p = Program([
  const SetLogic(logic: core.Logic.QF_LIA),
  const DeclareVar(name: 'x', sort: core.SortInt()),
]);
print(p); // (set-logic QF_LIA)\n(declare-var x Int)
assert(parseProgram(p.toString()) == p); // round-trip is exact
```

## API

- [ConstraintInstr] (12 opcodes: `DeclareVar`, `DeclareFn`,
  `Assert`, `CheckSat`, `GetModel`, `GetUnsatCore`, `PushScope`,
  `PopScope`, `Reset`, `SetLogic`, `Echo`, `SetOption`) with
  [ConstraintInstr.mnemonic] and SMT-LIB-flavoured display;
  [OptionValue] (`Bool`, `Int`, `Str`).
- [Program] — validating constructor (scope balance, identifier
  safety; throws [ProgramError]), `Program.unchecked`,
  `instructions()`, `intoInstructions()`, `length`/`isEmpty`.
- [parseProgram] — s-expression tokenizer plus recursive-descent
  parser; throws [ParseError] (9 kinds with verbatim texts).

The text format diverges from strict SMT-LIB in three documented
places for round-trip exactness (`iff`, `(/ num den)` rationals,
`(BitVec w)`). Integers are [BigInt] (the reference's `i128`);
`Rational.of` panics (throws) on `(/ 1 0)` exactly like the
reference. Tokenizing is byte-level (offsets are byte offsets) and
preserves BOMs as ordinary atom characters, matching `from_utf8`.

## Validation

- **Unit** (`test/constraint_instructions_test.dart`): mirrors 55
  of 56 reference tests; the invalid-UTF-8 case is skipped with a
  note (its input is unrepresentable in Dart's `String`).
- **Edge** (`test/edge_test.dart`): 16 tests — every error value,
  parser shapes and exact offsets, BOM handling, integer lexing,
  and program API corners.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — program/predicate/sort round-trips,
  identifier-rule and scope-balance agreement.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; only [ParseError] and
  [ArgumentError] escape and accepted programs round-trip. Ad-hoc
  20,000-iteration runs over two more seeds: zero crashes.
- **Differential**: 1,000 hostile program texts against the
  compiled Rust reference through twin drivers, byte-comparing the
  verdict (reprint or exact error): zero mismatches (after the
  campaign caught a BOM-stripping divergence, fixed and pinned as
  a regression test).
- **Coverage**: 100% lines and all callable functions.
