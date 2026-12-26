## Unreleased - 2026-12-26 - value types and table element types are decoded in full (#23709)

- Params, results, locals, globals, struct fields and table element types use
  `ValueType::decode`, not one byte.
- A `0x63`/`0x64` table element type now consumes its heap type before the
  limits.
- Fails closed on: a function type after a struct type (it would be indexed
  wrongly), an imported table with an element type other than
  `funcref`/`externref`, and a non-null table element type with no
  initializer.
