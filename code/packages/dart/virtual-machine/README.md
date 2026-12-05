# coding_adventures_virtual_machine

Generic pluggable stack-based bytecode execution engine. Dart lane of
`virtual-machine`, ported from
[`code/packages/rust/virtual-machine`](../../rust/virtual-machine).

The reference crate is dependency-free and this port is too: the core
library has zero dependencies. The engine itself defines no semantics —
embedders register opcode handlers and builtin functions, then drive
execution with `execute` (run to completion, collecting traces) or `step`
(single instruction, returning its trace).

## Quick start

```dart
import 'package:coding_adventures_virtual_machine/virtual_machine.dart';

void main() {
  final vm = GenericVM();

  vm.registerOpcode(Opcodes.loadConst, (vm, instruction, code) {
    final operand = instruction.operand;
    if (operand is! IndexOperand) {
      throw const InvalidOperandError('LOAD_CONST needs an index operand');
    }
    vm.push(code.constants[operand.index]);
    return null;
  });
  vm.registerOpcode(Opcodes.add, (vm, instruction, code) {
    final b = vm.pop();
    final a = vm.pop();
    if (a is IntValue && b is IntValue) {
      vm.push(IntValue(a.value + b.value));
      return null;
    }
    throw const VMTypeError('ADD needs two ints');
  });
  vm.registerOpcode(Opcodes.halt, (vm, instruction, code) {
    vm.halted = true;
    return null;
  });

  final code = CodeObject(
    instructions: [
      Instruction(opcode: Opcodes.loadConst, operand: IndexOperand(0)),
      Instruction(opcode: Opcodes.loadConst, operand: IndexOperand(1)),
      const Instruction(opcode: Opcodes.add),
      const Instruction(opcode: Opcodes.halt),
    ],
    constants: [const IntValue(40), const IntValue(2)],
    names: [],
  );

  final traces = vm.execute(code);
  print(vm.stack); // [Int(42)]
  print(traces.length); // 4
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `Value::{Int,Float,Str,Bool,Code,Null}` | `IntValue` … `NullValue` | sealed class hierarchy |
| `Value::type_name` / `Display` | `typeName` / `toString` | same strings; `{}` float rendering matched |
| `VMError` variants | `VMError` sealed subclasses | identical `toString` texts |
| `TypeError` | `VMTypeError` | renamed: `dart:core` collision |
| `Instruction` / `Operand::{None,Index,Name,Immediate}` | same | `NoOperand` / `IndexOperand` / `NameOperand` / `ImmediateOperand` |
| `TypedVMValue`, `CodeObject`, `VMTrace`, `BuiltinFunction` | same names | same fields and semantics |
| `GenericVM` methods | same names | `execute`/`step`, frames, typed stack, freeze-guard |
| `Vec<Value>` storage | `List<Value>` | same element semantics |
| `println!` in `print`-style handlers | `print` | same stdout behavior |
| `inject_globals` | `injectGlobals` | overwrites existing keys, like the reference |
| panics (`panic!`, `unreachable!`, failed asserts) | `StateError` with identical text | fail-closed, never silent |

`==`/`hashCode` are implemented throughout for Dart citizenship. `NaN`
follows Dart `double` semantics.

## Errors

All execution errors are `VMError` subclasses with the reference's exact
messages (`StackUnderflowError`, `DivisionByZeroError`, `UnknownOpcodeError`,
`UndefinedVariableError`, `UndefinedFunctionError`, `VMTypeError`,
`RecursionLimitError`, `InvalidInstructionError`, `InvalidOperandError`,
`IndexOutOfBoundsError`, `AssertionFailedError`, `FrozenError`,
`UnknownBuiltinError`). Embedding bugs (pop from an empty typed stack,
unbalanced frames, operating on a frozen VM) raise `StateError` with the
reference's panic text.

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
