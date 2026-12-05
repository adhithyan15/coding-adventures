# coding_adventures_iir_refinement_pass (Dart)

LANG42 pre-codegen refinement obligation checker: scans an
emitted IIR module's call sites and return sites, resolves
argument evidence via lightweight constant propagation, and
discharges proof obligations through the refinement checker —
so a literal argument that provably violates a parameter
annotation becomes a compile error with a counter-example.
The Dart lane of the Rust `iir-refinement-pass` crate.

```dart
import 'package:coding_adventures_iir_refinement_pass/iir_refinement_pass.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;

final module = iir.IIRModule(name: 'test.twig', language: 'twig');
final errors = checkModule(module, RefinementMode.Lenient);
print(errors); // [] — no obligations, no violations
```

## API

- [ConstMap]/[buildConstMap] — single forward scan of `const`
  integer literals per function; a second write to the same
  destination evicts the entry (values are [BigInt], the
  reference's `i128`).
- [RefinementMode] — [RefinementMode.Lenient] (the default:
  only `ProvenUnsafe` becomes an error) vs
  [RefinementMode.Strict] (`Unknown` also becomes an error).
- [RefinementError] — one violation: containing `function`,
  human-readable `site`, [BigInt] `counterExample` (zero for
  strict-mode `Unknown`), and solver `description`; [String]
  rendering matches the reference `error[E0042]` format exactly.
- [checkCalls] — each `call` against the callee's
  `paramRefinements`; malformed calls, external callees, and
  unannotated parameters are skipped gracefully.
- [checkReturns] — each `ret` against the function's own
  `returnRefinement`.
- [checkModule] — the entry point: const-map, call sites, then
  return sites, per function in definition order.

Integers are unbounded ([BigInt], the reference's `i128`
domain); the pass itself is pure and total — it never throws.

## Validation

- **Unit** (`test/const_prop_test.dart`,
  `test/call_checker_test.dart`, `test/ret_checker_test.dart`,
  `test/refinement_pass_test.dart`): mirrors all 32 reference
  tests.
- **Edge** (`test/edge_test.dart`): 16 tests — triple-write
  eviction, unnamed/sourceless consts, malformed and external
  calls, ragged and null annotations, non-integer operands,
  evicted-variable returns, and the exact error display.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — determinism/totality, lenient
  errors as a subsequence of strict errors, unannotated
  cleanliness, ConstMap snapshot laws, and verdict agreement
  with direct checker calls.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes decode into
  modules and the model asserts totality, determinism,
  mode-subset, and error-shape invariants.
- **Differential**: 2 × 1,000 generated modules (two seeds)
  against the compiled Rust reference through twin drivers,
  comparing per-mode error counts, fields, and rendered
  displays: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions (the only `FN` record without hit data is the
  implicit `RefinementMode` constructor, which runs only as
  compile-time const evaluation and cannot be invoked from
  Dart code).
