# S7b binding parser and kit handler

- Added a bounded, data-only Warrant v2 binding parser and validator with opaque
  parser-owned handles, the closed 39 `BindingInvalid` reasons, deterministic
  eleven-key normalization and strict phase ordering.
- Added `v2-binding` to the kit runner and ran all 176 committed `ir.core` cases,
  including named wrong-parser controls and a corrupted-expectation check.
- Preserved ordered record-field and variant-constructor metadata in `TypeTable`
  behind runtime read-only maps; regression tests prove the metadata is detached
  from caller mutation.
- Validated locally decidable R79 directive forms in the line phase, validated
  kit context and corpus op type references before classifying binding bytes,
  and applied R83 immutability to named record/variant host representations.
