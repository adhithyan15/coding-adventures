# coding_adventures_smt_lib_format (Dart)

Strict SMT-LIB v2 reader/writer over the Constraint-VM IR: parses
`.smt2` text into validated constraint-instructions programs and
writes programs back, one command per line. The Dart lane of the
Rust `smt-lib-format` crate.

```dart
import 'package:coding_adventures_smt_lib_format/smt_lib_format.dart';

final program = read('''
(set-logic QF_LIA)
(declare-const x Int)
(assert (>= x 0))
(check-sat)
''');
print(program.length); // 4
print(write(program)); // the same four commands, one per line
```

## API

- [read]/[readWithLimit] — parse strict SMT-LIB v2 into a
  validated [Program](https://github.com/adhithyan15/coding-adventures/tree/main/code/packages/dart/constraint-instructions);
  throws [SmtLibError] (11 variants with verbatim texts).
  Parenthesis nesting is capped at [defaultMaxDepth] (1024);
  [readWithLimit] overrides the cap.
- [write] — render a program, one command per line.
- [SmtLibError] — sealed error type (`UnexpectedEof`,
  `UnexpectedCloseParen` with byte offsets, `BadString`,
  `BadInt`, `BadCommand`, `UnknownCommand`, `BadSort`,
  `BadLogic`, `BadTerm`, `Program`, `TooDeep`).

Three documented divergences from the internal IR text format:
`=` always reads as `Eq` (SMT-LIB overloads it with `Iff`, so
`Iff` round-trips lossily); rationals write as `(/ num den)`
while bare decimals also read; bit-vectors use `(_ BitVec w)`.
Multi-binder quantifiers lower to nested single-binder ones;
`(push N)`/`(pop N)` expand to N scopes (capped at 10,000).
`set-info` and `exit` are accepted and skipped.

Integers are range-checked at i128 (out-of-range atoms lex as
symbols, exactly like the reference); rationals reject zero
denominators and `i128::MIN` operands with `BadTerm`/`BadInt`
rather than throwing. Byte offsets are UTF-8 byte offsets, and
BOMs are preserved as ordinary characters. Lone surrogates —
unrepresentable in the reference's `&str` input — fail closed
with `BadString`.

## Validation

- **Unit** (`test/smt_lib_format_test.dart`): mirrors 44 of 46
  reference tests; the two invalid-UTF-8 cases are skipped with
  notes (their inputs are unrepresentable in Dart's `String`).
- **Edge** (`test/edge_test.dart`): 42 tests — every error value
  with exact texts, tokenizer corners (comments, escapes,
  byte offsets, BOMs, lone surrogates), lexing edges, command/
  sort/term arity and shape errors, quantifier precedence, and
  exact writer output.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — program and predicate
  round-trips, the Iff→Eq loss, writer determinism, and
  push/pop expansion counts.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; only [SmtLibError] escapes and
  accepted programs re-print and re-parse identically.
- **Differential**: 2,000 hostile SMT-LIB texts against the
  compiled Rust reference through twin drivers, byte-comparing
  the verdict (reprint or exact error): zero mismatches (after
  the campaign caught a BOM-stripping divergence in atom
  slices, fixed and pinned as a regression test).
- **Coverage**: 100% lines, branches, and functions.
