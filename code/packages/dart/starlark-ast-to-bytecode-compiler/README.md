# coding_adventures_starlark_ast_to_bytecode_compiler

Starlark AST-to-bytecode compiler: all grammar rule handlers over the
in-lane `GenericCompiler`. Dart lane of
`starlark-ast-to-bytecode-compiler`, ported from
[`code/packages/rust/starlark-ast-to-bytecode-compiler`](../../rust/starlark-ast-to-bytecode-compiler).

Only `createStarlarkCompiler()` is public, like the reference.
Dependencies are the in-lane bytecode-compiler, starlark-compiler
(`Op`, operator maps), and virtual-machine (path dependencies, like
the reference's path deps).

## Quick start

```dart
import 'package:coding_adventures_bytecode_compiler/bytecode_compiler.dart';
import 'package:coding_adventures_starlark_ast_to_bytecode_compiler/starlark_ast_to_bytecode_compiler.dart';
import 'package:coding_adventures_starlark_compiler/starlark_compiler.dart';

void main() {
  final compiler = createStarlarkCompiler();
  final code = compiler.compile(
    ASTNode(ruleName: 'atom', children: [
      const TokenChild(TokenNode(tokenType: 'INT', value: '42')),
    ]),
    Op.halt.byteValue,
  );
  print(code.constants); // [Int(42)]
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `op(Op::X)` | `Op.x.byteValue` | same discriminants (verified by differential) |
| `binary_op_map` / `compare_op_map` / `augmented_assign_map` | same names from the starlark-compiler lane | fresh map per call, like the reference |
| private `fn` handlers | private top-level functions | registered by tear-off |
| `expect(msg)` | `StateError(msg)` | identical texts |
| indexing panics | `RangeError` via direct indexing | same fail-fast shape |
| `parse().unwrap_or(0/0.0)` | `tryParse(...) ?? 0/0.0` | identical on lexer-produced spellings |
| `parse_string_literal` | byte-wise port over UTF-8 bytes | non-ASCII bytes become Latin-1 chars, exactly like `byte as char` |
| `trim_matches` | local helper | same strip order |
| `Value::Code(Box::new(..))` | `CodeValue(..)` | same pool shape |
| `if` scan quirk | same | a condition with no following suite never advances — the reference hangs identically; real parser output never has that shape |

The reference's private helpers (`op`, `parse_string_literal`,
`extract_simple_name`) stay private: their unit tests port as
behavioral mirrors through compiled output, never as new API.

## Errors

Malformed ASTs fail fast: missing `for`/`def`/`lambda`/comprehension
parts throw `StateError` with the reference's exact `expect` texts;
empty child lists throw `RangeError` where the reference panics on
indexing. Well-formed trees never throw.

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
fixed seeds); the hostile-input campaign in `test/fuzz_test.dart`
(in-lane `fuzz`, fixed seed). Both are deterministic: same code, same
results, every run.
