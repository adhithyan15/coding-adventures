## [Unreleased] - author annotations; trust has no meaning

- `@key`, `@key(value)` and `@ns::key(value)` on clauses, table rows,
  statemachines, premises and inferences. Carried, never interpreted.
- `trust X` is now sugar for `@trust(X)` and accepts any identifier. There is no
  default tier. A premise kind accepts any identifier and is the annotation
  `kind`. `AnnotationBound` errors bound keys, values, counts and program size.
- **Breaking:** `Annotation::Trust`, `TrustTierName`,
  `AdapterError::UnknownTrustTier` and `LowerError::ArgUnknownPremiseKind` are
  removed; `DuplicateAnnotation.name` is a `String`.
- Every recorded formula abstention charges its annotation maps to the
  program bound, so dependents of one abstained binding cannot multiply them
  without limit.
