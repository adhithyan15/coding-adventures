# coding_adventures_dynval_runtime (Dart)

Lispy language runtime: tagged values, heap objects, symbol
interning, builtins, and the `dyn_*` ABI surface. The Dart lane
of the Rust `dynval-runtime` crate (LANG20 PR 2).

```dart
import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart'
    as builtins;

final sum = builtins.add([LispyValue.fromInt(40), LispyValue.fromInt(2)]);
```

## API

- [LispyValue] — tagged 64-bit values (`fromInt`/`fromBool`/
  `symbol`/`fromHeap`/`fromRawBits`, `nil`/`trueValue`/
  `falseValue`, predicates, accessors, `bits`, exact display).
- [HeapStore]-backed heap: [ConsCell]/[Closure]/[LangString],
  [allocCons]/[allocClosure]/[allocBuiltinClosure]/
  [allocString], [car]/[cdr]/[isCons]/[isClosure]/
  [asClosure]/[isString]/[stringBytes], [setFieldUnchecked],
  [headerOf]/[payloadForHeader].
- [intern]/[nameOf]/[len] — the isolate-global intern table.
- Builtins (`src/builtins.dart`) — arithmetic, comparisons,
  pairs, predicates, logic, lists, symbols, strings, chars,
  conversions, `print`, `_move`, `dynNil`/`dynSymbol`/
  `makeClosure`/`makeBuiltinClosure`, [valuesEqual].
- ABI (`src/abi.dart`) — [dynPairNew]/[dynPairFirst]/
  [dynPairRest]/[dynSymbol]/[dynMakeClosure]/
  [dynApplyClosure]/[dynClosureCaptureCount], [notAPairMessage].
- [LispyBinding]/[LispyClass]/[LispyICEntry] — the concrete
  `LangBinding` (identity hash, structural equality, tracing,
  dispatch errors, builtin resolution, materialisation).

Porting notes: heap "pointers" are slot addresses into an
isolate-global store (the leak model — slots live forever);
fabricated slots fail closed with [StateError] where the
reference has undefined behavior. `int`/`bool` constructors are
named `fromInt`/`fromBool` (`int`/`bool` would shadow core
types); `print` keeps its name via `stdout.writeln`. Heap
`car`/`cdr` win the barrel (like the reference crate root);
builtins' `car`/`cdr`/`dynSymbol` need the prefixed import
above. `dynSymbol` takes a [String] (the invalid-UTF-8 panic
has no Dart expression). UTF-8 decodes keep a leading BOM and
`string->number` matches `parse::<i64>`'s shape first (Dart's
decoder and `tryParse` are both more lenient than `from_utf8`/
`parse`).

## Validation

- **Unit** (`test/value_test.dart`, `test/intern_test.dart`,
  `test/heap_test.dart`, `test/abi_test.dart`,
  `test/binding_test.dart`, `test/builtins_test.dart`,
  `test/surface_test.dart`): mirrors all 180 portable
  reference tests (187 minus 7 ABI-layout tests: `size_of`/
  `align_of`/offset assertions have no Dart meaning).
- **Edge** (`test/edge_test.dart`): 34 tests — unknown tags,
  accessor nones, equality, fail-closed slots, builtin
  closures, displays, ABI errors, binding corners,
  resolve-all table, float/derived materialisation,
  wrong-arity sweep, makers, extremes, conversions, shapes,
  improper lists, true-i64 overflow, the 4096-pair cap,
  Rust-whitespace trimming, and BOM preservation.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — value codec laws, list model,
  string model, intern laws, and arithmetic model.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes drive values,
  builtins, heap, and interning and the model asserts
  totality, determinism, and agreement.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the compiled Rust reference through twin drivers,
  comparing structural values and errors: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
