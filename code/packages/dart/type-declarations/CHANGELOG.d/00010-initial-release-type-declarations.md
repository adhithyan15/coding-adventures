## 0.1.0

- Initial Dart lane of the type-declarations data model:
  `TypeDeclarations` (alias resolution with a 33-advance depth
  guard, union-variant lookup), the sealed `KindDecl` vocabulary
  with IIR hints, `NamedTypeDecl` (`RecordDecl` / `UnionDecl` /
  `AliasDecl`), `FieldDecl` / `VariantDecl`, `TypedModeDecl`, and
  the annotated tree (`AnnotatedNode` / `AnnotatedChild`). Zero
  runtime dependencies, mirroring the reference.
- Tests mirror the reference suite (all 14 unit tests; the 3
  doctest examples' assertions are covered by the unit mirrors),
  plus value-semantics tests, 8 seeded property tests over the
  in-lane `pbt` package (including resolve idempotence/soundness),
  and a 2,000-iteration hostile alias-table fuzz campaign over the
  in-lane `fuzz` package; 100% line coverage, all functions but the
  `TypedModeDecl` synthetic enum constructor (uncoverable by any
  test — merged-lane precedent).
