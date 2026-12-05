# coding_adventures_lang_refinement_checker (Dart)

LANG23 refinement proof-obligation checker: per-binding
obligations, function-scope CFG walks, module-scope call-site
reasoning, and program-scope annotation auditing — all discharged
through the constraint solver. The Dart lane of the Rust
`lang-refinement-checker` crate.

```dart
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart';

final ann = rlt.RefinedType.refined(
  const rlt.KindInt(),
  rlt.Range(lo: BigInt.one, hi: BigInt.from(256), inclusiveHi: false),
);
final out = Checker().check(ann, Concrete(BigInt.from(25)));
print(out.isSafe()); // true — 25 ∈ [1, 256)
```

## API

- [Checker]/[Evidence]/[CheckOutcome] — per-binding refutation
  (`E(x) ∧ ¬P(x)`): `Concrete` values evaluate directly with a
  solver fallback, `Predicated` evidence runs a two-pass
  check-then-model query, `Unconstrained` yields [Unknown].
  Outcomes are [ProvenSafe], [ProvenUnsafe] (with
  [CounterExample]), and [Unknown].
- [Obligation]/[checkAll] — labelled batch checking.
- [FunctionChecker] — CFG walks ([CfgNode], [BranchGuard],
  [ReturnValue]) with path-sensitive predicate scopes,
  [FunctionSignature] seeding, and [FunctionCheckResult]
  aggregates; [substituteVar] remaps guard variables.
- [ModuleChecker] — cross-function calls ([ModuleCfgNode],
  [CallArg]) against a [ModuleScope] registry with per-symbol
  opt-out, collecting [FunctionBodyCheckResult].
- [ProgramChecker] — solver-free annotation audit
  ([ProgramModule]) with [ViolationKind], [AnnotationViolation],
  and [ProgramCheckResult] (counts, messages, violating
  modules); return-type checking is opt-in.

Resource guards (CFG depth, return-site and call-site counts,
substitution depth) degrade to [Unknown] rather than crashing.
Iteration over a [ModuleScope] follows insertion order (the
reference documents an unspecified per-run `HashMap` order;
insertion order refines that contract).

## Validation

- **Unit** (`test/checker_test.dart`,
  `test/function_checker_test.dart`,
  `test/module_checker_test.dart`,
  `test/program_checker_test.dart`): mirrors all 90 reference
  tests (22 + 25 + 21 + 22).
- **Edge** (`test/edge_test.dart`): 27 tests — outcome values,
  solver-fallback paths, opaque propagation, sentinel texts,
  arity mismatches, silent module guards, scope iteration,
  violation values, and exact message formats.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — check determinism and totality,
  unrefined safety, substitution idempotence, accessor
  consistency, and audit consistency.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; checking is total and
  deterministic and accessors stay consistent.
- **Differential**: 1,500 recipe cases against the compiled Rust
  reference through twin drivers, byte-comparing outcomes with
  counter-examples and reasons, per-site results, aggregates,
  and sorted audit verdicts: zero mismatches (violation order
  is normalized on both sides — the reference documents it as
  nondeterministic).
- **Coverage**: 100% lines, branches, and functions.
