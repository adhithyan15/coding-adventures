# coding_adventures_lang_refinement_protocol (Dart)

Generic protocol wiring the refinement solver into any type
checker: implement [RefinementBridge] once for a language to get
[checkCallSiteRefinements] (call-site proof obligations) and
[computeIfNarrowing] (flow-sensitive narrowing from `if` guards)
for free. The Dart lane of the Rust
`lang-refinement-protocol` crate (LANG54).

```dart
import 'package:coding_adventures_lang_refinement_protocol/lang_refinement_protocol.dart';

final diags = checkCallSiteRefinements(
  bridge,
  'f',
  1,
  1,
  argExprs,
  argKinds,
  paramRefinements,
  RefinementMode.Strict,
);
```

## API

- [RefinementBridge] — the three-method bridge (`evidenceFor`,
  `narrowingFacts`, `narrowKind`) generic over a language's
  `Expr` and `Kind` types.
- [RefinementMode] — `Lenient` vs `Strict` handling of
  `Unknown` outcomes.
- [RefinementDiagnostic] — message plus 1-indexed line/column,
  with value equality.
- [NarrowedBindings] — true/false branch `(variable, kind)`
  bindings from guard narrowing.
- [checkCallSiteRefinements] — per-argument obligations with
  exact diagnostic messages; skips unannotated positions and
  ignores extra arguments.
- [computeIfNarrowing] — true-branch narrowing plus
  negation-based false-branch narrowing, skipping
  out-of-scope variables.

The dependency lanes are imported directly (no re-exports, so
`Predicate` never becomes ambiguous — see the
`lang-refined-types` barrel docs):

```dart
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart'
    as lrc;
```

## Validation

- **Unit** (`test/protocol_test.dart`): mirrors all 14 reference
  tests, including the mock bridge.
- **Edge** (`test/edge_test.dart`): 10 tests — ragged
  exprs/kinds/annotations, multi-violation order, exact
  diagnostic messages, diagnostic equality, refinement
  merging, and bindings construction.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — determinism/totality, lenient
  errors as a subsequence of strict errors, unannotated
  silence, narrowing branch-shape laws, and verdict agreement
  with direct checker calls.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes decode into call
  sites and guards and the model asserts totality,
  determinism, mode-subset, branch shape, and diagnostic
  shape.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the compiled Rust reference through twin drivers
  sharing the mock bridge, comparing diagnostics and
  narrowed bindings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions (the only `FN` record without hit data is the
  implicit `RefinementMode` constructor, which runs only as
  compile-time const evaluation).
