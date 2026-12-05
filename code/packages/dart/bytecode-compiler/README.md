# coding_adventures_bytecode_compiler

Generic pluggable AST-to-bytecode compiler. Dart lane of
`bytecode-compiler`, ported from
[`code/packages/rust/bytecode-compiler`](../../rust/bytecode-compiler).

Register a handler per AST rule name, then compile trees into `CodeObject`s
the [`virtual-machine`](../virtual-machine) lane executes. Only dependency
is the in-lane virtual-machine (path dependency, like the reference's
`virtual-machine = { path = "../virtual-machine" }`).

## Quick start

```dart
import 'package:coding_adventures_bytecode_compiler/bytecode_compiler.dart';
import 'package:coding_adventures_virtual_machine/virtual_machine.dart';

void main() {
  final compiler = GenericCompiler();
  compiler.registerRule('number', (compiler, node) {
    final first = node.children.first;
    if (first is TokenChild) {
      final idx =
          compiler.addConstant(IntValue(int.parse(first.token.value)));
      compiler.emit(Opcodes.loadConst, IndexOperand(idx));
    }
  });

  final code = compiler.compile(
    ASTNode(ruleName: 'number', children: [
      const TokenChild(TokenNode(tokenType: 'INTEGER', value: '42')),
    ]),
    Opcodes.halt,
  );
  print(code.constants); // [Int(42)]
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `ASTNode` / `TokenNode` | same names | `children` copied defensively |
| `ASTChild::{Node, Token}` | `NodeChild` / `TokenChild` | sealed hierarchy |
| `CompileHandler` fn type | `CompileHandler` typedef | same signature |
| `CompilerScope` | same name | constructor internal (reference `new` is private) |
| `GenericCompiler` methods | same names | `emit`/`emitJump`/`patchJump`/`currentOffset`/`addConstant`/`addName`/`enterScope`/`exitScope`/`compileNested`/`compileNode`/`compileToken`/`compile` |
| `exit_scope` panic | `StateError` | identical text |
| `patch_jump` OOB | silent no-op | same `get_mut` guard |
| single active scope | same | re-entering drops the outer scope, exactly like the reference |
| `compile` builds from top-level lists | same | even when called inside a scope |
| `parse().unwrap_or(0)` | `int.tryParse(...) ?? 0` | same fallback |

`==`/`hashCode` are implemented throughout for Dart citizenship. No custom
`toString`s: the reference only derives `Debug` for these types, and the
virtual-machine lane sets the same precedent.

## Errors

The compiler itself is infallible except for `exitScope` with no active
scope (`StateError('Cannot exit scope: no active scope')`). Handler and
execution failures surface as the virtual-machine lane's `VMError`s.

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
