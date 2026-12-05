# coding_adventures_assembler

ARM assembly parser and binary encoder. Dart lane of `assembler`,
ported from [`code/packages/rust/assembler`](../../rust/assembler).

The reference crate is dependency-free and this port is too: the core
library has zero dependencies.

## Quick start

```dart
import 'package:coding_adventures_assembler/assembler.dart';

void main() {
  final asm = Assembler();
  final instructions =
      asm.parse('MOV R0, #42\nADD R2, R0, R1');
  final binary = asm.encode(instructions);
  print(binary.map((w) => w.toRadixString(16)));
  // (e3a0002a, e0802001)
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `ArmOpcode` discriminants | `ArmOpcode.value` | identical values |
| `ArmInstruction` / `Operand2` | sealed hierarchies | same shapes and equality |
| `AssemblerError` + `Display` | sealed errors + `toString` | exact texts; thrown, not returned |
| `Assembler::parse` / `encode` | same names | same two passes; labels persist across parses |
| `str::trim` / `is_whitespace` | spelled Rust `White_Space` set | Dart's trim/`\s` differ on NEL/NBSP |
| `str::lines` | split on `\n`, strip one `\r` | identical line model |
| `parse::<u32>` / `from_str_radix` | hand parser | `int.tryParse` trims whitespace and admits 64-bit values; both rejected like Rust |
| `split_operands` | plain comma split | the implementation, not its docstring (no bracket awareness) |
| `u32` words | `int` words | always below 2³² |

Mnemonics are uppercased before matching (errors carry the uppercased
form); `#`-less numbers route to registers and fail there, exactly
like the reference.

## Errors

All parse failures throw `AssemblerError` variants with the exact
reference texts. `encode` is total over parsed output (the reference
returns `Result` but has no error path either).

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
