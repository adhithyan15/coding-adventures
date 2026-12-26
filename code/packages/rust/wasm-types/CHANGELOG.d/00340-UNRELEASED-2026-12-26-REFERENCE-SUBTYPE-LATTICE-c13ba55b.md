## Unreleased - 2026-12-26 - reference subtype lattice and value-type decoder (#23709)

- New `RefType`, `CompositeKind` and `AbstractHeapType::is_subtype_of`: the
  whole reference lattice, including nullability and concrete types under
  their abstract supertypes.
- New `ValueType::decode`, the one decoder for value types (single-byte
  shorthands and `0x63`/`0x64` followed by an `s33` heap type).
- New variant `ValueType::NonNullAbstractRef`; every abstract heap type now has
  a value type, so `HeapType::to_value_type` no longer returns `Option`.
- **Breaking:** `is_bottom_subtype_of` and `is_non_null_subtype_of`, and their
  tests, are removed in favour of `RefType::is_subtype_of`. `I31ref` is now
  treated as `(ref null i31)`, which its byte means, not `(ref i31)`.
