# coding_adventures_lang_runtime_core (Dart)

Language-agnostic runtime substrate: the [LangBinding] contract
every language implements, plus shared value, cache, header,
deopt, visitor, and error types. The Dart lane of the Rust
`lang-runtime-core` crate (LANG20).

```dart
import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart'
    as runtime;

class MyBinding extends runtime.LangBinding<MyValue, MyClass, MyEntry> {
  // ... 15 methods, 3 type parameters, languageName
}
```

## API

- [LangBinding] — the plug-in contract (`Value`/`ClassRef`/
  `ICEntry` type parameters, 15 methods, [languageName]).
  Trait statics become instance methods (Dart has no abstract
  statics); `Result` returns throw [RuntimeError]; raw
  pointers become object references.
- [SymbolId]/[ICId]/[ClassId]/[DeoptAnchor] — ordered 32-bit
  newtypes with `sym#`/`ic#`/`cls#`/`anchor#` displays.
- [BoxedReprToken] — deopt representation discriminators.
- [ObjectHeader]/[HeaderFlags] — the uniform heap preamble
  (16-byte layout asserted structurally; `gc_word` is a plain
  `int` since isolates never share memory).
- [InlineCache]/[ICState]/[ICInvalidator] — the
  Uninit→Mono→Poly→Mega state machine with saturating
  counters.
- [NativeLocation]/[RegisterEntry]/[FrameDescriptor]/
  [InlinedDeoptDescriptor] — deopt metadata.
- [ValueVisitor]/[RootVisitor]/[RootSlot] — GC visitor traits
  (the raw-pointer slot becomes a mutable cell object).
- [RuntimeError] — sealed dispatch errors with exact displays.
- [DispatchCx]/[BuiltinFn] — dispatch context and builtin
  handler shape (throwing, not `Result`-returning).

`TypeError` keeps its reference name and therefore shadows
`dart:core`'s `TypeError` under unprefixed imports — hence the
prefixed import above. Integer fields document the reference's
`u32`/`i32`/`u64` domains; callers pass in-range values.

## Validation

- **Unit** (`test/value_test.dart`, `test/error_test.dart`,
  `test/object_test.dart`, `test/ic_test.dart`,
  `test/deopt_test.dart`, `test/visitor_test.dart`,
  `test/binding_test.dart`, `test/surface_test.dart`):
  mirrors all 62 portable reference tests (70 minus 8
  ABI-layout tests: `size_of`/`align_of`/offset assertions
  have no Dart meaning).
- **Edge** (`test/edge_test.dart`): 19 tests — ordering and
  equality laws, header mutability, descriptor equality,
  default no-ops, DerivedPtr materialisation, float
  saturation, unknown tags, and view immutability.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — IC model agreement, id order
  laws, flag laws, frame model agreement, and error
  displays.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes drive caches,
  headers, frames, and visitors and the model asserts the
  state machine, flags, agreement, and recording.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the compiled Rust reference through twin drivers
  sharing the mock binding, comparing IC traces, binding
  verdicts, headers, and displays: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
