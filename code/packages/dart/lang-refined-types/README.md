# coding_adventures_lang_refined_types (Dart)

LANG23 refinement type data model: base kinds, the predicate
algebra with smart constructors and simplification, and lowering
to solver predicates. The Dart lane of the Rust
`lang-refined-types` crate.

```dart
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as refined;

final t = refined.RefinedType.refined(
  const refined.KindInt(),
  refined.Range(lo: BigInt.zero, hi: BigInt.from(128), inclusiveHi: false),
);
print(t); // i64 where x ∈ [0, 128)
print(t.predicate?.toConstraintPredicate('x')); // (>= x 0) ∧ (< x 128)
```

Import with a prefix — both this library and
`constraint_core` export a `Predicate`.

## API

- [Kind] — sealed base-kind hierarchy (`Int`, `I8`–`I32`,
  `U8`–`U64`, `F32`, `Float`, `Bool`, `Nil`, `Str`, `Any`,
  `ClassId`) with [Kind.fromTypeHint]/[Kind.asTypeHint],
  [Kind.isSolverSupported], [Kind.integerBounds], and
  [Kind.isInteger].
- [Predicate] — sealed refinement algebra (`Range`,
  `Membership`, `And`, `Or`, `Not`, `LinearCmp`, `Opaque`)
  with smart constructors ([Predicate.and]/[or]/[not]),
  [Predicate.simplify], [Predicate.canonicalise],
  [Predicate.toConstraintPredicate] (null for [Opaque]),
  total [Predicate.compareTo], and canonical hashing.
- [VarId]/[CmpOp] — linear-constraint variables and operators.
- [RefinedType] — kind plus optional predicate, with
  `unrefined`/`refined` constructors and [RefinedType.displayStr].

Integer bounds are [BigInt] (the reference's `i128`), accepted
without range checks like the sibling lane's `PInt`. Two
reference-faithful quirks, both verified per-instance against
the reference: `simplify` and `canonicalise` flatten after
dedup/sort, so the fixed point needs two passes (single-pass
idempotence does not hold); the single-element smart-constructor
identities reshape `And`/`Or` inputs, tautologies, empty
memberships, and double negations.

## Validation

- **Unit** (`test/refined_type_test.dart`,
  `test/kind_test.dart`, `test/predicate_test.dart`): mirrors
  all 41 reference tests.
- **Edge** (`test/edge_test.dart`): 32 tests — full kind
  coverage, equality/ordering/hash corners, constructor
  shapes, merge/canonicalise corners, lowering shapes, exact
  display strings, and refined-type corners.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — double-pass fixed points,
  canonicalise order freedom, lowering totality, guarded
  smart-constructor identities, and compare laws.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; the algebra laws hold on hostile
  trees and nothing escapes.
- **Differential**: 1,000 recipe cases against the compiled Rust
  reference through twin drivers, byte-comparing display,
  simplify, canonicalise (first and second passes),
  fixed-point and identity verdicts, lowering, equality,
  ordering, kind queries, and refined-type display: zero
  mismatches.
- **Coverage**: 100% lines, branches, and functions.
