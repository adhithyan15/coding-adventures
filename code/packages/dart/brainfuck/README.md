# coding_adventures_brainfuck

Brainfuck on the GenericVM: translator, tape machine, and
grammar-driven lexer/parser. Dart lane of `brainfuck`, ported from
[`code/packages/rust/brainfuck`](../../rust/brainfuck).

Three modules mirror the reference crate: `lexer.dart` (tokenize over
`code/grammars/brainfuck/brainfuck.tokens`), `parser.dart` (parse over
`code/grammars/brainfuck/brainfuck.grammar`), and `brainfuck.dart`
(the translator plus the `BrainfuckVM` tape executor). Dependencies
are the in-lane grammar-tools, lexer, parser, and virtual-machine
(path dependencies, like the reference's path deps).

## Quick start

```dart
import 'package:coding_adventures_brainfuck/brainfuck.dart';

void main() {
  final result = executeBrainfuck(
    '++++++++[>++++[>++>+++>+++>+<<<<-]>+>+>->>+[<]<-]>>.>---.+++++++..+++.>>.<-.<.+++.------.--------.>>+.>++.',
    '',
  );
  print(result.output); // Hello World!
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `OP_*` consts / `TAPE_SIZE` | `opRight` … `opHalt` / `tapeSize` | same values |
| `translate` | same name | `Err(String)` → `FormatException`, message verbatim |
| `BrainfuckVM::new` | `BrainfuckVM(inputData)` | unnamed constructor; input via UTF-8 bytes like `.bytes()` |
| `execute` / `step` | `execute` / private `_step` | same loop, same trace shape, same description strings |
| `OP_OUTPUT` char cast | `String.fromCharCode` | identical scalars for bytes 0–255 |
| wrapping arithmetic | `& 0xFF` | identical wrap |
| `BrainfuckResult` | same name | no `==` (reference derives none either) |
| `execute_brainfuck` | `executeBrainfuck` | translate errors → `FormatException`; `VMError`s propagate structured (reference folds them into `"Execution error: {e}"`) |
| `create_brainfuck_lexer` / `tokenize_brainfuck` | same names | `LexerError` propagates (reference panics; unreachable in practice) |
| `create_brainfuck_parser` / `parse_brainfuck` | same names | `GrammarParseError` propagates (reference returns `"Brainfuck parse failed: {e}"`) |
| `MAX_RULE_DEPTH = 170` | `maxRuleDepth = 170` | same cap, same counting |

The `_token_grammar.dart` / `_parser_grammar.dart` files are generated
from the shared grammars and checked in (see the `// Regenerate with`
headers); re-run generation plus `dart format` if the grammars change.

## Errors

`translate` throws `FormatException` with the reference's exact texts
for unmatched brackets. Parsing throws the parser lane's
`GrammarParseError` (including the depth-guard trip). Execution throws
the virtual-machine lane's `VMError`s with exact texts
(`LOOP_START`/`LOOP_END` target errors, unknown opcodes, PC bounds).

## Development

```sh
dart pub get
dart format --set-exit-if-changed .
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage \
  --function-coverage --fail-under=95
```

Property tests live in `test/properties_test.dart` (in-lane `pbt`,
fixed seeds); the hostile-input campaigns in `test/fuzz_test.dart`
(in-lane `fuzz`, fixed seeds). Execution fuzzing uses loop-free
sources only — loops are Turing-complete, so unbounded execution is
inherent (same as the reference). All suites are deterministic: same
code, same results, every run.
