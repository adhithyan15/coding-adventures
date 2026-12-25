## [0.9.0] — 2026-06-27 (LANG-FULL E4 — string op taxonomy, VM slice)

Defines the shared string type helper and six E4 string opcodes for downstream
passes to classify before backend lowering lands.

- New **`STR_TYPE`** constant and `is_str_type(type_hint)` helper for the
  `"str"` scalar type.
- New **`is_string_op(op)`** predicate covering `str_const`, `str_len`,
  `str_index`, `str_concat`, `str_eq`, and `print_str`.
- `str_const`/`str_len`/`str_index`/`str_concat`/`str_eq` are value-producing;
  `print_str` is side-effecting; `str_concat` is marked allocating because it
  creates a fresh immutable string value.

