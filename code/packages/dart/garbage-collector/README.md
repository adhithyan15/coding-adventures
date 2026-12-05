# coding_adventures_garbage_collector

Language-agnostic memory management framework: heap objects, a
mark-and-sweep collector, and an interning symbol table. Dart lane
of `garbage-collector`, ported from
[`code/packages/rust/garbage-collector`](../../rust/garbage-collector).

The reference crate is dependency-free and this port is too: the core
library has zero dependencies.

## Quick start

```dart
import 'package:coding_adventures_garbage_collector/garbage_collector.dart';

void main() {
  final gc = MarkAndSweepGC();
  final root = gc.allocate(ConsCell(42, -1));
  gc.allocate(Symbol('temp'));
  print(gc.collect([AddressValue(root)])); // 1
  print(gc.heapSize()); // 1
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `Value::{Int,Address,Str,Bool,Nil,List}` | `IntValue` … `ListValue` | sealed hierarchy, same equality |
| `HeapObject` trait | `HeapObject` abstract class | `references` / `isMarked` / `marked=` / `typeName` |
| `ConsCell` / `Symbol` / `LispClosure` | same names | public mutable fields, like the reference |
| `GarbageCollector` trait | same name | `derefMut` delegates to `deref` (references need no borrow split) |
| `GcStats` | same name | same fields and equality |
| `MarkAndSweepGC` | same name | same address space (from `0x10000`), counters, mark/sweep order |
| `SymbolTable<'a>` | `SymbolTable` | holds a shared collector reference (no borrow checker) |
| `i as usize` in int-root scan | `value >= 0` guard | equivalent: heap keys are small non-negative addresses, so wrapped negatives could never match |
| `len` / `is_empty` | `length` / `isEmpty` getters | Dart collection vocabulary |

`Symbol` shadows `dart:core`'s rarely used `Symbol` inside this
library; this is intentional and matches the reference name.

## Errors

The collector is total over hostile inputs: unknown addresses are
ignored during marking, `deref` returns null when absent, and nothing
throws.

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
