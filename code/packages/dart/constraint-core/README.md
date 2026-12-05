# coding_adventures_constraint_core (Dart)

Predicate AST, sorts, logics, theories, rationals, and
normalisation passes for the generic Constraint-VM: pure data and
algorithms, no solver state, no I/O. The Dart lane of the Rust
`constraint-core` crate.

```dart
import 'package:coding_adventures_constraint_core/constraint_core.dart';

final p = Predicate.and([
  PGe(const PVar('x'), PInt(BigInt.one)),
  PLe(const PVar('x'), PInt(BigInt.from(100))),
]);
print(p); // (and (>= x 1) (<= x 100))
print(p.toCnf()); // already CNF
print(depthOf(p)); // 2
```

## API

- [Predicate] (24 variants, structural equality, s-expression
  [Predicate.toString]): smart constructors [Predicate.and] /
  [Predicate.or] / [Predicate.not] that simplify on construction.
- Passes: [Predicate.toNnf] (De Morgan, negated-comparison
  flipping, `¬(a ⇔ b)` as XOR), [Predicate.toCnf] (naive
  distribution with a [maxCnfClauses] budget; throws
  [FormatException] with the reference's exact text),
  [Predicate.simplify] (folding, flattening, dedup, decided ITE),
  [Predicate.freeVars] (sorted set, quantifier-aware),
  [depthOf] (saturating past [maxPredicateDepth]).
- [Sort] (`Bool`, `Int`, `Real`, `BitVec`, `Array`,
  `Uninterpreted`), [Logic] (SMT-LIB names), [Theory], [Rational]
  (`num`/`den` normalized, GCD-reduced; [ArgumentError] with the
  reference's texts), [inferSort] over a [SortEnv] (throws
  [SortError]: [UnknownVar], [SortMismatch], [Indeterminate]).

Integers are [BigInt] (the reference's `i128`); counts are 64-bit
signed. `Rational.of` is the reference's `Rational::new`, and
variant classes carry a `P`/`Sort` prefix (Dart has no enum
variants). `hashCode`s exist only for Dart's `==` contract where
the reference does not hash. Inference checks both `Implies`/`Iff`
arms only after inferring both, matching the reference's `?`
order for which error surfaces first.

## Validation

- **Unit** (`test/constraint_core_test.dart`): mirrors all 47
  reference tests plus the doctest.
- **Edge** (`test/edge_test.dart`): 26 tests — rational
  normalization and i128 boundaries, NNF/CNF shapes and
  idempotence, the exact budget text, simplify corners, quantifier
  shadowing, depth shapes and saturation, every sort error and
  display string, every display shape, and full value semantics.
- **Property** (`test/prop_test.dart`): 6 seeded properties over
  the in-lane `pbt` package — NNF idempotence, simplify structure,
  free-variable scoping, depth rules, rational normalization, CNF
  shape.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; only [FormatException] and
  [SortError] escape and every result is deterministic. Ad-hoc
  20,000-iteration runs over two more seeds: zero crashes.
- **Differential**: 1,000 stack-machine recipes against the
  compiled Rust reference through twin drivers, byte-comparing
  every pass's display text, free vars, depth, and sort inference:
  zero mismatches (after the campaign caught an inference
  error-precedence divergence, fixed and pinned as a regression
  test).
- **Coverage**: 100% lines and all callable functions (the lone
  misses are the synthetic `Logic`/`Theory` enum constructors,
  which cannot be invoked).
