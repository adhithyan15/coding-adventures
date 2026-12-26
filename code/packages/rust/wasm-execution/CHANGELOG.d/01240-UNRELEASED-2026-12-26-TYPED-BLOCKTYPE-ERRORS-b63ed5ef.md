## Unreleased - 2026-12-26 - unreadable block types are typed errors (#23709)

- **Breaking:** `decode_function_body` returns `Result<_, BlockTypeError>`.
  Block types are read with the bounded `s33` decoder; a negative number that
  is not a value type, or an over-long index, is no longer guessed at.
- `ValueType::NonNullAbstractRef` defaults like other references.
