### Harden sort inference, quantifier NNF, and fallible Rational construction (VER39)

- `infer_sort` now validates index and value sorts on `Select` and `Store`, and rejects non-numeric sorts (`Bool`, `Array`, `Uninterpreted`) on `Add`, `Sub`, and `Mul`.
- `Predicate::to_nnf` now pushes negation across `Forall` and `Exists` quantifiers.
- Added `Rational::try_new` so callers parsing external literals can handle zero denominators and `i128::MIN` without panicking.
