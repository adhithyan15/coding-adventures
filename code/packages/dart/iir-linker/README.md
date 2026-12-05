# coding_adventures_iir_linker (Dart)

Static linker for `IIRModule`s: [link] merges compilation units
into one self-contained module — resolving imports, checking
types and entry points, renaming colliding private functions,
and rewriting every function-name operand. The Dart lane of the
Rust `iir-linker` crate (LANG33).

```dart
import 'package:coding_adventures_iir_linker/iir_linker.dart';

final merged = link([math, app]);
```

## API

- [LinkError] — sealed failure modes (`Unresolved`,
  `TypeMismatch`, `DuplicateExport`, `ConflictingExport`,
  `DuplicateModuleName`, `UnresolvedEntryPoint`,
  `UndeclaredCall`) with exact display texts.
- [LinkErrors] — the batch carrier `link` throws (the
  reference returns `Vec<LinkError>`; Dart has no
  multi-error return, so the batch is thrown, never
  truncated).
- [ResolvedExport], [buildExportMap], [checkModuleNames],
  [checkEntryPoint], [checkFunctionReferences],
  [resolveImports], [verifyImportsAgainst] — the resolution
  pass.
- [mergeModules] — renaming plus call rewriting plus
  assembly; [functionNameSlot], [functionNameOperand],
  [rewriteInstr], [rewriteFunction], [firstFreeSuffix] are
  public here (crate-internal in the reference) because Dart
  tests live outside the library.
- [link], [linkStrict] (first error only), [verifyImports],
  [IIRLinker] — entry points.

The reference's debug-only one-owner re-assertion
(`debug_assertions` + `should_panic` test) is intentionally
not ported: debug-only panics are never reproduced, and
`link` enforces the rule via [ConflictingExport] first.

## Validation

- **Unit** (`test/error_test.dart`, `test/resolve_test.dart`,
  `test/linker_test.dart`, `test/merge_test.dart`): mirrors
  all 54 runnable reference tests (55 minus the debug-only
  panic test).
- **Edge** (`test/edge_test.dart`): 21 tests — display
  escapes, equality/hash laws, the error carrier, export
  gaps, triple names, import-local entry points, reference
  dedup and slots, return/combined mismatches, direct-merge
  leniency, alias rewrites, rewrite misses, empty links,
  ceiling merging, and field preservation.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — determinism, merged-shape
  laws, single-module identity, rewrite locality, and
  relink stability.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes decode into
  module sets and the model asserts determinism, merge
  shape, and exact error behavior.
- **Differential**: 2 × 1,000 generated link cases (two seeds)
  against the compiled Rust reference through twin drivers,
  comparing merged modules and error lists: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
